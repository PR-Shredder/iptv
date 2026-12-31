using Kijkluik.Core;
using Kijkluik.ViewModels;
using Kijkluik.Views;
using LibVLCSharp.MAUI;
using Microsoft.Extensions.Logging;

namespace Kijkluik;

public static class MauiProgram
{
    public static MauiApp CreateMauiApp()
    {
        var builder = MauiApp.CreateBuilder();
        builder
            .UseMauiApp<App>()
            .ConfigureMauiHandlers(handlers => handlers.AddHandler<VideoView, VideoViewHandler>())
            .ConfigureFonts(fonts =>
            {
                fonts.AddFont("OpenSans-Regular.ttf", "OpenSansRegular");
                fonts.AddFont("OpenSans-Semibold.ttf", "OpenSansSemibold");
                fonts.AddFont("fa-solid-900.ttf", "Icons");
            });

#if WINDOWS
        // Arrow keys only move the focus; Enter or Space opens the item.
        Microsoft.Maui.Controls.Handlers.Items.CollectionViewHandler.Mapper.AppendToMapping("Keyboard",
            (handler, _) => handler.PlatformView.SingleSelectionFollowsFocus = false);
#endif

        var services = builder.Services;
        services.AddHttpClient(PlaylistImporter.HttpClientName, http => http.DefaultRequestHeaders.UserAgent.ParseAdd("Kijkluik/1.0"))
            .ConfigurePrimaryHttpMessageHandler(() => new SocketsHttpHandler { AutomaticDecompression = System.Net.DecompressionMethods.All });
        services.AddSingleton(new AppDatabase(Path.Combine(FileSystem.AppDataDirectory, "kijkluik.db3")));
        services.AddSingleton<ProfileRepository>();
        services.AddSingleton<PlaylistRepository>();
        services.AddSingleton<ChannelRepository>();
        services.AddSingleton<EpgRepository>();
        services.AddSingleton<FavoriteRepository>();
        services.AddSingleton<WatchProgressRepository>();
        services.AddSingleton<XtreamClient>();
        services.AddSingleton<PlaylistImporter>();
        services.AddSingleton<AppState>();

        services.AddSingleton<AppShell>();
        services.AddTransient<LibraryViewModel>();
        services.AddTransient<GuideViewModel>();
        services.AddTransient<GuidePage>();
        services.AddTransient<SettingsViewModel>();
        services.AddTransient<SettingsPage>();
        services.AddTransient<AddPlaylistViewModel>();
        services.AddTransient<AddPlaylistPage>();
        services.AddTransient<DetailViewModel>();
        services.AddTransient<DetailPage>();
        services.AddTransient<PlayerViewModel>();
        services.AddTransient<PlayerPage>();

#if DEBUG
        builder.Logging.AddDebug();
#endif
        return builder.Build();
    }
}
