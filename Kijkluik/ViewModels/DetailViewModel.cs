using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Kijkluik.Core;

namespace Kijkluik.ViewModels;

/// <summary>A film or series, with its episodes when the provider offers them.</summary>
public partial class DetailViewModel(AppState state, XtreamClient xtream, FavoriteRepository favorites, WatchProgressRepository progress)
    : ObservableObject, IQueryAttributable
{
    [ObservableProperty] private Channel? _item;
    [ObservableProperty] private string? _description;
    [ObservableProperty] private List<Channel> _episodes = [];
    [ObservableProperty] private bool _isBusy;
    [ObservableProperty] private bool _isFavorite;
    [ObservableProperty] private bool _canPlay;
    [ObservableProperty] private bool _canResume;
    [ObservableProperty] private string _resumeText = "";
    [ObservableProperty] private string? _error;

    public void ApplyQueryAttributes(IDictionary<string, object> query)
    {
        if (!query.TryGetValue("Item", out var value)) return;
        Item = (Channel)value;
        Description = Item.Description;
        CanPlay = Item.StreamUrl != "";
        query.Clear();
        _ = LoadAsync(Item);
    }

    async Task LoadAsync(Channel item)
    {
        IsFavorite = (await favorites.GetKeysAsync(state.Profile.Id)).Contains(item.Key);
        await UpdateResumeAsync();
        if (item.RemoteId == null || state.Playlist == null) return;
        IsBusy = true;
        try
        {
            if (item.Kind == MediaKind.Series) Episodes = await xtream.GetEpisodesAsync(state.Playlist, item);
            else Description ??= await xtream.GetMovieDescriptionAsync(state.Playlist, item);
        }
        catch (Exception ex) when (ex is HttpRequestException or OperationCanceledException or System.Text.Json.JsonException)
        {
            Error = Errors.Describe(ex);
        }
        finally { IsBusy = false; }
    }

    public async Task UpdateResumeAsync()
    {
        if (Item is not { StreamUrl: not "" } item) return;
        var resume = (await progress.GetAsync(state.Profile.Id, item.Key))?.ResumeMs ?? 0;
        CanResume = resume > 0;
        ResumeText = "Verder kijken vanaf " + PlayerViewModel.Clock(resume);
    }

    [RelayCommand] Task ResumeAsync() => PlayAsync(Item!, false);

    [RelayCommand] Task PlayFromStartAsync() => PlayAsync(Item!, true);

    [RelayCommand] Task PlayEpisodeAsync(Channel episode) => PlayAsync(episode, false);

    Task PlayAsync(Channel channel, bool fromStart)
    {
        var parameters = new Dictionary<string, object> { ["Item"] = channel, ["FromStart"] = fromStart };
        if (channel != Item) parameters["Parent"] = Item!;
        return Shell.Current.GoToAsync("speler", parameters);
    }

    [RelayCommand]
    async Task ToggleFavoriteAsync()
    {
        IsFavorite = !IsFavorite;
        await favorites.SetAsync(state.Profile.Id, Item!.Key, IsFavorite);
        state.Changed();
    }
}
