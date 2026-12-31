using Kijkluik.Core;

namespace Kijkluik;

/// <summary>The active playlist and profile, remembered between runs.</summary>
public class AppState(PlaylistRepository playlists, ProfileRepository profiles, PlaylistImporter importer)
{
    Task? _loading;

    public Playlist? Playlist { get; private set; }
    public Profile Profile { get; private set; } = new();

    /// <summary>Goes up whenever lists on other pages are out of date.</summary>
    public int Version { get; private set; }

    public Task EnsureLoadedAsync() => _loading ??= LoadAsync();

    async Task LoadAsync()
    {
        var allProfiles = await profiles.GetAllAsync();
        Profile = allProfiles.Find(p => p.Id == Preferences.Get("profile", 0)) ?? allProfiles[0];
        var allPlaylists = await playlists.GetAllAsync();
        Playlist = allPlaylists.Find(p => p.Id == Preferences.Get("playlist", 0)) ?? allPlaylists.FirstOrDefault();
        Changed();
        if (Playlist is { EpgUrl: not null } playlist && !(playlist.EpgRefreshedUtc > DateTime.UtcNow.AddHours(-12)))
            _ = RefreshGuideAsync(playlist);
    }

    async Task RefreshGuideAsync(Playlist playlist)
    {
        try
        {
            if (await Task.Run(() => importer.ImportEpgAsync(playlist)) > 0) Changed();
        }
        catch (Exception ex)
        {
            // Offline at startup is normal; the stored guide stays. "Vernieuwen" does report errors.
            System.Diagnostics.Debug.WriteLine(ex);
        }
    }

    public void Use(Playlist? playlist)
    {
        Playlist = playlist;
        Preferences.Set("playlist", playlist?.Id ?? 0);
        Changed();
    }

    public void Use(Profile profile)
    {
        Profile = profile;
        Preferences.Set("profile", profile.Id);
        Changed();
    }

    public void Changed() => Version++;
}

public static class Errors
{
    public static string Describe(Exception ex) => ex switch
    {
        HttpRequestException { StatusCode: { } code } => $"De server gaf een fout terug ({(int)code}).",
        HttpRequestException => "De server is niet bereikbaar. Controleer het adres en je verbinding.",
        OperationCanceledException => "De server reageert niet op tijd.",
        System.Text.Json.JsonException => "De server gaf een onverwacht antwoord. Is dit een Xtream Codes-server?",
        System.Xml.XmlException => "De programmagids is beschadigd of geen XMLTV-bestand.",
        _ => ex.Message,
    };
}
