using Kijkluik.ViewModels;

namespace Kijkluik.Views;

public partial class PlayerPage : ContentPage
{
    readonly PlayerViewModel _vm;
    readonly IDispatcherTimer _hideTimer;
    bool _closing;

    public PlayerPage(PlayerViewModel vm)
    {
        InitializeComponent();
        BindingContext = _vm = vm;
        vm.Finished += () => _ = CloseAsync();
        _hideTimer = Dispatcher.CreateTimer();
        _hideTimer.Interval = TimeSpan.FromSeconds(4);
        _hideTimer.IsRepeating = false;
        _hideTimer.Tick += (_, _) =>
        {
            // Keep the controls while paused, dragging or showing an error.
            if (_vm.IsPlaying && !_vm.IsSeeking) Controls.IsVisible = false;
            else _hideTimer.Start();
        };
        WhenVideoReady(options => _ = _vm.StartAsync(options));
    }

    // Implemented per platform in Platforms/<platform>/PlayerPage.<platform>.cs.
    partial void WhenVideoReady(Action<string[]> start);
    partial void Enter();
    partial void Leave();
    partial void ToggleFullscreen();

    protected override void OnAppearing()
    {
        base.OnAppearing();
        DeviceDisplay.KeepScreenOn = true;
        ShowControls();
        Enter();
    }

    protected override async void OnDisappearing()
    {
        base.OnDisappearing();
        DeviceDisplay.KeepScreenOn = false;
        _hideTimer.Stop();
        Leave();
        await _vm.StopAsync();
    }

    protected override bool OnBackButtonPressed()
    {
        _ = CloseAsync();
        return true;
    }

    /// <summary>Stops first: on Windows LibVLC must not draw into a view that has already been removed.</summary>
    async Task CloseAsync()
    {
        if (_closing) return;
        _closing = true;
        await _vm.StopAsync();
        await Shell.Current.GoToAsync("..");
    }

    void ShowControls()
    {
        Controls.IsVisible = true;
        _hideTimer.Stop();
        _hideTimer.Start();
    }

    void OnTapped(object? sender, TappedEventArgs e)
    {
        if (Controls.IsVisible) Controls.IsVisible = false;
        else ShowControls();
    }

    void OnPointerMoved(object? sender, PointerEventArgs e) => ShowControls();

    void OnBackClicked(object? sender, EventArgs e) => _ = CloseAsync();

    void OnFullscreenClicked(object? sender, EventArgs e) => ToggleFullscreen();

    void OnDragStarted(object? sender, EventArgs e) => _vm.IsSeeking = true;

    void OnDragCompleted(object? sender, EventArgs e)
    {
        _vm.SeekTo(((Slider)sender!).Value);
        _vm.IsSeeking = false;
        ShowControls();
    }
}
