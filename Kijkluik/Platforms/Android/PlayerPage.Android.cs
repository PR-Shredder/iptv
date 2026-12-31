using AndroidX.Core.View;

namespace Kijkluik.Views;

public partial class PlayerPage
{
    Window? _window;

    partial void WhenVideoReady(Action<string[]> start) => Video.Loaded += (_, _) => start([]);

    partial void Enter()
    {
        SetSystemBars(false);
        if (_window != null) return;
        _window = Window;
        // Android takes the video surface away in the background, so free the player and pick up again on return.
        _window.Stopped += OnStopped;
        _window.Resumed += OnResumed;
    }

    partial void Leave()
    {
        SetSystemBars(true);
        if (_window == null) return;
        _window.Stopped -= OnStopped;
        _window.Resumed -= OnResumed;
        _window = null;
    }

    async void OnStopped(object? sender, EventArgs e) => await _vm.StopAsync();

    async void OnResumed(object? sender, EventArgs e)
    {
        SetSystemBars(false);
        if (!_closing) await _vm.ResumeAfterSuspendAsync();
    }

    static void SetSystemBars(bool visible)
    {
        if (Platform.CurrentActivity?.Window is not { } window
            || WindowCompat.GetInsetsController(window, window.DecorView) is not { } controller) return;
        controller.SystemBarsBehavior = WindowInsetsControllerCompat.BehaviorShowTransientBarsBySwipe;
        if (visible) controller.Show(WindowInsetsCompat.Type.SystemBars());
        else controller.Hide(WindowInsetsCompat.Type.SystemBars());
    }
}
