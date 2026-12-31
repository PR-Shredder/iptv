namespace Kijkluik;

public partial class App : Application
{
    readonly AppShell _shell;

    public App(AppShell shell)
    {
        InitializeComponent();
        UserAppTheme = AppTheme.Dark;
        _shell = shell;
    }

    protected override Window CreateWindow(IActivationState? activationState) =>
        // Android may ask for the window again after the activity was destroyed.
        Windows.Count > 0 ? Windows[0] : new Window(_shell)
        {
            Title = "Kijkluik", Width = 1200, Height = 780, MinimumWidth = 420, MinimumHeight = 480,
        };
}
