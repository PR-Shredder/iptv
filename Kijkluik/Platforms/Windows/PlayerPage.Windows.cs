using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Kijkluik.Views;

public partial class PlayerPage
{
    Microsoft.UI.Xaml.UIElement? _root;

    // LibVLC can only draw once the view has a swap chain, and needs its address at creation.
    partial void WhenVideoReady(Action<string[]> start) => Video.HandlerChanged += (_, _) =>
    {
        if (Video.Handler?.PlatformView is LibVLCSharp.Platforms.Windows.VideoView view)
            view.Initialized += (_, e) => start(e.SwapChainOptions);
    };

    Microsoft.UI.Xaml.Window? NativeWindow => Window?.Handler?.PlatformView as Microsoft.UI.Xaml.Window;

    partial void Enter()
    {
        _root = NativeWindow?.Content;
        if (_root != null) _root.PreviewKeyDown += OnKeyDown;
    }

    partial void Leave()
    {
        if (_root != null) _root.PreviewKeyDown -= OnKeyDown;
        _root = null;
        if (NativeWindow?.AppWindow is { Presenter.Kind: AppWindowPresenterKind.FullScreen } window)
            window.SetPresenter(AppWindowPresenterKind.Default);
    }

    partial void ToggleFullscreen()
    {
        if (NativeWindow?.AppWindow is not { } window) return;
        window.SetPresenter(window.Presenter.Kind == AppWindowPresenterKind.FullScreen
            ? AppWindowPresenterKind.Default : AppWindowPresenterKind.FullScreen);
    }

    void OnKeyDown(object sender, KeyRoutedEventArgs e)
    {
        switch (e.Key)
        {
            case VirtualKey.Space: _vm.TogglePlayCommand.Execute(null); break;
            case VirtualKey.Left: _vm.SeekTo(_vm.Position - 10_000); break;
            case VirtualKey.Right: _vm.SeekTo(_vm.Position + 10_000); break;
            case VirtualKey.F or VirtualKey.F11: ToggleFullscreen(); break;
            case VirtualKey.Escape when NativeWindow?.AppWindow.Presenter.Kind == AppWindowPresenterKind.FullScreen: ToggleFullscreen(); break;
            case VirtualKey.Escape: _ = CloseAsync(); break;
            default: return;
        }
        e.Handled = true;
        ShowControls();
    }
}
