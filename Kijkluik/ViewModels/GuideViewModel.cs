using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Kijkluik.Core;

namespace Kijkluik.ViewModels;

public record ProgramItem(string Time, string Title, string? Description, bool IsNow);

public partial class GuideViewModel(AppState state, ChannelRepository channels, EpgRepository epg) : ObservableObject
{
    // The importer stores yesterday up to three days ahead.
    const int FirstDay = -1, LastDay = 3;

    int _loadedVersion = -1;

    [ObservableProperty] private List<Channel> _channelList = [];
    [ObservableProperty] private Channel? _selectedChannel;
    [ObservableProperty] private List<ProgramItem> _programs = [];
    [ObservableProperty] private bool _isEmpty;
    [ObservableProperty] private string _dayText = "Vandaag";
    [ObservableProperty, NotifyCanExecuteChangedFor(nameof(PreviousDayCommand)), NotifyCanExecuteChangedFor(nameof(NextDayCommand))]
    private int _day;

    public async Task AppearAsync()
    {
        await state.EnsureLoadedAsync();
        if (_loadedVersion != state.Version)
        {
            _loadedVersion = state.Version;
            var selected = SelectedChannel?.Key;
            ChannelList = state.Playlist == null ? [] : await channels.GetWithGuideAsync(state.Playlist.Id);
            IsEmpty = ChannelList.Count == 0;
            SelectedChannel = ChannelList.Find(c => c.Key == selected) ?? ChannelList.FirstOrDefault();
        }
        await LoadProgramsAsync();
    }

    partial void OnSelectedChannelChanged(Channel? value) => _ = LoadProgramsAsync();

    partial void OnDayChanged(int value)
    {
        DayText = value switch
        {
            -1 => "Gisteren",
            0 => "Vandaag",
            1 => "Morgen",
            _ => DateTime.Today.AddDays(value).ToString("dddd d MMMM", new System.Globalization.CultureInfo("nl-NL")),
        };
        _ = LoadProgramsAsync();
    }

    async Task LoadProgramsAsync()
    {
        if (SelectedChannel is not { } channel)
        {
            Programs = [];
            return;
        }
        var day = DateTime.Today.AddDays(Day);
        var now = DateTime.UtcNow;
        var found = await epg.GetBetweenAsync(channel.PlaylistId, channel.TvgId!, day.ToUniversalTime(), day.AddDays(1).ToUniversalTime());
        if (channel != SelectedChannel) return;
        Programs = found.Select(p => new ProgramItem(
            $"{p.StartUtc.ToLocalTime():HH:mm} – {p.EndUtc.ToLocalTime():HH:mm}", p.Title, p.Description, p.StartUtc <= now && now < p.EndUtc)).ToList();
    }

    [RelayCommand(CanExecute = nameof(CanGoBack))] void PreviousDay() => Day--;
    [RelayCommand(CanExecute = nameof(CanGoForward))] void NextDay() => Day++;
    bool CanGoBack => Day > FirstDay;
    bool CanGoForward => Day < LastDay;

    [RelayCommand]
    Task WatchAsync() => SelectedChannel == null ? Task.CompletedTask
        : Shell.Current.GoToAsync("speler", new Dictionary<string, object> { ["Item"] = SelectedChannel });
}
