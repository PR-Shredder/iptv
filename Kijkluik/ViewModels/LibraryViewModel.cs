using System.Collections.ObjectModel;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Kijkluik.Core;

namespace Kijkluik.ViewModels;

public partial class ChannelItem(Channel channel) : ObservableObject
{
    public Channel Channel { get; } = channel;
    [ObservableProperty] private string? _nowPlaying;
    [ObservableProperty] private bool _isFavorite;
}

/// <summary>One of the three lists: live channels, films or series.</summary>
public partial class LibraryViewModel(AppState state, ChannelRepository channels, FavoriteRepository favorites, EpgRepository epg) : ObservableObject
{
    const int PageSize = 100;
    const string AllGroups = "Alle categorieën";

    CancellationTokenSource _search = new();
    HashSet<string> _favoriteKeys = [];
    int _loadedVersion = -1, _generation;
    bool _updatingGroups, _loadingMore, _reachedEnd;

    public MediaKind Kind { get; set; }
    public ObservableCollection<ChannelItem> Items { get; } = [];

    [ObservableProperty] private List<string> _groups = [AllGroups];
    [ObservableProperty] private string? _selectedGroup = AllGroups;
    [ObservableProperty] private string _searchText = "";
    [ObservableProperty] private ChannelFilter _filter;
    [ObservableProperty] private bool _isBusy;
    [ObservableProperty] private string _emptyText = "";
    [ObservableProperty] private bool _needsPlaylist;

    public async Task AppearAsync()
    {
        await state.EnsureLoadedAsync();
        if (_loadedVersion != state.Version)
        {
            _loadedVersion = state.Version;
            var groups = state.Playlist == null ? [] : await channels.GetGroupsAsync(state.Playlist.Id, Kind);
            _updatingGroups = true;
            var selected = SelectedGroup;
            Groups = [AllGroups, .. groups];
            SelectedGroup = selected != null && Groups.Contains(selected) ? selected : AllGroups;
            _updatingGroups = false;
            await ReloadAsync();
        }
        else if (Filter == ChannelFilter.Recent) await ReloadAsync();
        else await UpdateNowPlayingAsync(Items);
    }

    partial void OnSelectedGroupChanged(string? value)
    {
        if (!_updatingGroups) _ = ReloadAsync();
    }

    partial void OnFilterChanged(ChannelFilter value) => _ = ReloadAsync();

    async partial void OnSearchTextChanged(string value)
    {
        _search.Cancel();
        var search = _search = new();
        try
        {
            await Task.Delay(250, search.Token);
            await ReloadAsync();
        }
        catch (OperationCanceledException) { }
    }

    [RelayCommand]
    void SetFilter(string filter) => Filter = Enum.Parse<ChannelFilter>(filter);

    async Task ReloadAsync()
    {
        // A newer reload makes the result of this one worthless.
        var generation = ++_generation;
        NeedsPlaylist = state.Playlist == null;
        IsBusy = true;
        _favoriteKeys = await favorites.GetKeysAsync(state.Profile.Id);
        var page = await LoadPageAsync(0);
        if (generation != _generation) return;
        Items.Clear();
        foreach (var item in page) Items.Add(item);
        IsBusy = false;
        EmptyText = NeedsPlaylist ? "Nog geen afspeellijst. Voeg er een toe om te beginnen."
            : SearchText.Trim() != "" ? "Niets gevonden. Probeer een andere zoekterm of categorie."
            : Filter == ChannelFilter.Favorites ? "Nog geen favorieten. Tik op de ster naast een titel."
            : Filter == ChannelFilter.Recent ? "Je hebt hier nog niets bekeken."
            : "Deze afspeellijst heeft hier niets.";
    }

    [RelayCommand]
    async Task LoadMoreAsync()
    {
        if (_loadingMore || _reachedEnd || IsBusy) return;
        _loadingMore = true;
        try
        {
            var generation = _generation;
            var page = await LoadPageAsync(Items.Count);
            if (generation == _generation)
                foreach (var item in page) Items.Add(item);
        }
        finally { _loadingMore = false; }
    }

    async Task<List<ChannelItem>> LoadPageAsync(int offset)
    {
        if (state.Playlist == null) return [];
        var group = SelectedGroup == AllGroups ? null : SelectedGroup;
        var found = await channels.FindAsync(new(state.Playlist.Id, state.Profile.Id, Kind, SearchText, group, Filter), offset, PageSize);
        _reachedEnd = found.Count < PageSize;
        var items = found.Select(c => new ChannelItem(c) { IsFavorite = _favoriteKeys.Contains(c.Key) }).ToList();
        await UpdateNowPlayingAsync(items);
        return items;
    }

    async Task UpdateNowPlayingAsync(IReadOnlyCollection<ChannelItem> items)
    {
        if (Kind != MediaKind.Live || state.Playlist == null || items.Count == 0) return;
        var current = await epg.GetCurrentAsync(state.Playlist.Id, DateTime.UtcNow);
        foreach (var item in items.ToList())
            item.NowPlaying = current.GetValueOrDefault(item.Channel.TvgId?.ToLowerInvariant() ?? "")?.Title;
    }

    [RelayCommand]
    async Task ToggleFavoriteAsync(ChannelItem item)
    {
        item.IsFavorite = !item.IsFavorite;
        await favorites.SetAsync(state.Profile.Id, item.Channel.Key, item.IsFavorite);
        if (Filter == ChannelFilter.Favorites && !item.IsFavorite) Items.Remove(item);
    }

    [RelayCommand]
    Task OpenAsync(ChannelItem item) =>
        Shell.Current.GoToAsync(Kind == MediaKind.Live ? "speler" : "details", new Dictionary<string, object> { ["Item"] = item.Channel });

    [RelayCommand]
    Task AddPlaylistAsync() => Shell.Current.GoToAsync("toevoegen");
}
