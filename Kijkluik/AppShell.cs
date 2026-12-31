using Kijkluik.Core;
using Kijkluik.ViewModels;
using Kijkluik.Views;

namespace Kijkluik;

public class AppShell : Shell
{
    public AppShell(IServiceProvider services)
    {
        Title = "Kijkluik";
        FlyoutBehavior = FlyoutBehavior.Disabled;

        Page Library(MediaKind kind) => new LibraryPage(services.GetRequiredService<LibraryViewModel>(), kind);
        var tabs = new TabBar();
        tabs.Items.Add(Tab("live", "Live", Icons.Tv, () => Library(MediaKind.Live)));
        tabs.Items.Add(Tab("films", "Films", Icons.Film, () => Library(MediaKind.Movie)));
        tabs.Items.Add(Tab("series", "Series", Icons.Clapperboard, () => Library(MediaKind.Series)));
        tabs.Items.Add(Tab("gids", "Gids", Icons.Calendar, services.GetRequiredService<GuidePage>));
        tabs.Items.Add(Tab("beheer", "Beheer", Icons.Gear, services.GetRequiredService<SettingsPage>));
        Items.Add(tabs);

        Routing.RegisterRoute("toevoegen", typeof(AddPlaylistPage));
        Routing.RegisterRoute("details", typeof(DetailPage));
        Routing.RegisterRoute("speler", typeof(PlayerPage));
    }

    static ShellContent Tab(string route, string title, string glyph, Func<object> createPage) => new()
    {
        Route = route,
        Title = title,
        Icon = new FontImageSource { FontFamily = "Icons", Glyph = glyph, Size = 22 },
        ContentTemplate = new DataTemplate(createPage),
    };
}

/// <summary>Glyphs from Font Awesome Free (OFL 1.1).</summary>
public static class Icons
{
    public const string Tv = "\uf26c", Film = "\uf008", Clapperboard = "\ue131", Calendar = "\uf073", Gear = "\uf013",
        Star = "\uf005", Play = "\uf04b", Pause = "\uf04c", Back = "\uf060", Expand = "\uf065", Trash = "\uf1f8",
        Refresh = "\uf2f1", Left = "\uf053", Right = "\uf054";
}
