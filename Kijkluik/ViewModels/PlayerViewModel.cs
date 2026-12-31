using System.Globalization;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Kijkluik.Core;
using LibVLCSharp.Shared;

namespace Kijkluik.ViewModels;

public partial class PlayerViewModel(AppState state, WatchProgressRepository progress) : ObservableObject, IQueryAttributable
{
    LibVLC? _vlc;
    MediaPlayer? _active;
    string[] _options = [];
    Channel? _item, _parent;
    bool _fromStart, _starting, _hasPlayed;
    long _resumeMs;
    DateTime _savedUtc;

    [ObservableProperty] private MediaPlayer? _player;
    [ObservableProperty] private string _title = "";
    [ObservableProperty] private bool _isBusy = true;
    [ObservableProperty] private string? _error;
    [ObservableProperty, NotifyPropertyChangedFor(nameof(PlayIcon))] private bool _isPlaying;
    [ObservableProperty] private bool _canSeek;
    [ObservableProperty, NotifyPropertyChangedFor(nameof(TimeText))] private double _position;
    [ObservableProperty, NotifyPropertyChangedFor(nameof(TimeText))] private double _duration = 1;

    public string PlayIcon => IsPlaying ? Icons.Pause : Icons.Play;
    public string TimeText => $"{Clock((long)Position)} / {Clock((long)Duration)}";
    public bool IsSeeking { get; set; }
    bool IsLive => _item?.Kind == MediaKind.Live;

    /// <summary>Raised when a film or episode has ended.</summary>
    public event Action? Finished;

    public static string Clock(long ms) => TimeSpan.FromMilliseconds(ms).ToString(ms >= 3_600_000 ? @"h\:mm\:ss" : @"m\:ss");

    public void ApplyQueryAttributes(IDictionary<string, object> query)
    {
        if (!query.TryGetValue("Item", out var item)) return;
        _item = (Channel)item;
        _parent = query.TryGetValue("Parent", out var parent) ? (Channel)parent : null;
        _fromStart = query.TryGetValue("FromStart", out var fromStart) && (bool)fromStart;
        Title = _item.Name;
        query.Clear();
    }

    /// <summary>Call once the video view can render. The options tie LibVLC to that view on Windows.</summary>
    public async Task StartAsync(string[] options)
    {
        if (_item == null || Player != null || _starting) return;
        _starting = true;
        try
        {
            _options = options;
            if (!IsLive && !_fromStart && _resumeMs == 0)
                _resumeMs = (await progress.GetAsync(state.Profile.Id, _item.Key))?.ResumeMs ?? 0;
            _vlc = await Task.Run(() =>
            {
                LibVLCSharp.Shared.Core.Initialize();
                return new LibVLC(options);
            });
            _vlc.SetUserAgent("Kijkluik", "Kijkluik/1.0");
            var player = new MediaPlayer(_vlc);
            player.Playing += (_, _) => OnUi(player, OnPlaying);
            player.Paused += (_, _) => OnUi(player, () => IsPlaying = false);
            player.Buffering += (_, e) => OnUi(player, () => IsBusy = e.Cache < 100);
            player.LengthChanged += (_, e) => OnUi(player, () =>
            {
                CanSeek = !IsLive && e.Length > 0;
                if (e.Length > 0) Duration = e.Length;
            });
            player.TimeChanged += (_, e) => OnUi(player, () => OnTimeChanged(e.Time));
            player.EndReached += (_, _) => OnUi(player, OnEnded);
            player.EncounteredError += (_, _) => OnUi(player, () => Fail("Deze stream kan niet worden afgespeeld."));
            Player = _active = player;
            Play();
        }
        catch (Exception ex) when (ex is VLCException or DllNotFoundException)
        {
            Fail("De videospeler kon niet starten: " + ex.Message);
        }
        finally { _starting = false; }
    }

    /// <summary>LibVLC raises events on its own threads and does not allow calls back into it from there.</summary>
    void OnUi(MediaPlayer source, Action action) => MainThread.BeginInvokeOnMainThread(() =>
    {
        if (_active == source) action();
    });

    void Play()
    {
        Error = null;
        IsBusy = true;
        using var media = new Media(_vlc!, new Uri(_item!.StreamUrl));
        media.AddOption(":network-caching=1500");
        if (_resumeMs > 0) media.AddOption(":start-time=" + (_resumeMs / 1000).ToString(CultureInfo.InvariantCulture));
        Player!.Play(media);
    }

    void OnPlaying()
    {
        IsPlaying = true;
        IsBusy = false;
        if (!IsLive) return;
        _hasPlayed = true;
        _ = SaveProgressAsync();
    }

    void OnTimeChanged(long time)
    {
        IsBusy = false;
        if (IsLive) return;
        if (!IsSeeking) Position = time;
        _hasPlayed = true;
        _resumeMs = time;
        if (DateTime.UtcNow - _savedUtc > TimeSpan.FromSeconds(10)) _ = SaveProgressAsync();
    }

    async void OnEnded()
    {
        IsPlaying = false;
        if (IsLive)
        {
            Fail("De uitzending is gestopt.");
            return;
        }
        _resumeMs = (long)Duration;
        await SaveProgressAsync();
        Finished?.Invoke();
    }

    void Fail(string message)
    {
        IsBusy = IsPlaying = false;
        Error = message;
    }

    async Task SaveProgressAsync()
    {
        _savedUtc = DateTime.UtcNow;
        var duration = CanSeek ? (long)Duration : 0;
        await progress.SaveAsync(state.Profile.Id, _item!.Key, IsLive ? 0 : _resumeMs, duration);
        // Puts the series itself in "recent"; its episodes are not in the list.
        if (_parent != null) await progress.SaveAsync(state.Profile.Id, _parent.Key, 0, 0);
    }

    [RelayCommand]
    void TogglePlay()
    {
        if (Player == null || Error != null) return;
        Player.SetPause(IsPlaying);
    }

    [RelayCommand]
    async Task RetryAsync()
    {
        if (Player == null) await StartAsync(_options);
        else Play();
    }

    public void SeekTo(double ms)
    {
        if (Player == null || !CanSeek) return;
        Position = Math.Clamp(ms, 0, Duration);
        Player.Time = (long)Position;
    }

    /// <summary>Stops playback and frees the player; StartAsync continues at the same position.</summary>
    public async Task StopAsync()
    {
        if (_active is not { } player) return;
        // From here on OnUi drops every event of this player.
        _active = null;
        IsPlaying = false;
        // Stop waits for LibVLC's threads, which could be waiting for the UI thread.
        await Task.Run(player.Stop);
        Player = null;
        var vlc = _vlc;
        _vlc = null;
        await Task.Run(() =>
        {
            player.Dispose();
            vlc?.Dispose();
        });
        // Without this check a failed start would overwrite the stored position.
        if (_hasPlayed) await SaveProgressAsync();
    }

    public Task ResumeAfterSuspendAsync() => StartAsync(_options);
}
