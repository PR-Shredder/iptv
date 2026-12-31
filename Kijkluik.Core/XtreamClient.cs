using System.Text.Json;

namespace Kijkluik.Core;

/// <summary>Client for the Xtream Codes player API. Field types vary per provider, hence the tolerant JSON reading.</summary>
public class XtreamClient(IHttpClientFactory httpFactory)
{
    public async Task<List<Channel>> GetAllAsync(Playlist playlist, CancellationToken ct = default)
    {
        using (var login = await GetAsync(playlist, "", ct))
        {
            if (login.RootElement.ValueKind != JsonValueKind.Object
                || !login.RootElement.TryGetProperty("user_info", out var user) || Text(user, "auth") != "1")
                throw new InvalidOperationException("Inloggen mislukt. Controleer gebruikersnaam en wachtwoord.");
            if (Text(user, "status") is { } status && status != "Active")
                throw new InvalidOperationException($"Dit account is niet actief (status: {status}).");
        }
        var live = LoadAsync(playlist, MediaKind.Live, "get_live_categories", "get_live_streams", "stream_id", "stream_icon", ct);
        var movies = LoadAsync(playlist, MediaKind.Movie, "get_vod_categories", "get_vod_streams", "stream_id", "stream_icon", ct);
        var series = LoadAsync(playlist, MediaKind.Series, "get_series_categories", "get_series", "series_id", "cover", ct);
        return (await Task.WhenAll(live, movies, series)).SelectMany(x => x).ToList();
    }

    async Task<List<Channel>> LoadAsync(Playlist playlist, MediaKind kind, string categoryAction, string itemAction,
        string idField, string imageField, CancellationToken ct)
    {
        using var categories = await GetAsync(playlist, "&action=" + categoryAction, ct);
        var names = new Dictionary<string, string>();
        foreach (var category in Items(categories.RootElement))
            names[Text(category, "category_id") ?? ""] = Text(category, "category_name") ?? "";

        using var items = await GetAsync(playlist, "&action=" + itemAction, ct);
        var result = new List<Channel>();
        foreach (var item in Items(items.RootElement))
        {
            if (Text(item, idField) is not { } id) continue;
            result.Add(new Channel
            {
                Kind = kind,
                RemoteId = id,
                Name = Text(item, "name") ?? id,
                GroupTitle = names.GetValueOrDefault(Text(item, "category_id") ?? "") ?? "",
                LogoUrl = M3uParser.HttpUrlOrNull(Text(item, imageField)),
                TvgId = Text(item, "epg_channel_id"),
                Description = Text(item, "plot"),
                StreamUrl = kind switch
                {
                    MediaKind.Live => StreamUrl(playlist, "live", id, "m3u8"),
                    MediaKind.Movie => StreamUrl(playlist, "movie", id, Text(item, "container_extension") ?? "mp4"),
                    _ => "",
                },
            });
        }
        return result;
    }

    public async Task<string?> GetMovieDescriptionAsync(Playlist playlist, Channel movie, CancellationToken ct = default)
    {
        using var json = await GetAsync(playlist, "&action=get_vod_info&vod_id=" + Uri.EscapeDataString(movie.RemoteId!), ct);
        return json.RootElement.ValueKind == JsonValueKind.Object && json.RootElement.TryGetProperty("info", out var info)
            ? Text(info, "plot") ?? Text(info, "description") : null;
    }

    public async Task<List<Channel>> GetEpisodesAsync(Playlist playlist, Channel series, CancellationToken ct = default)
    {
        using var json = await GetAsync(playlist, "&action=get_series_info&series_id=" + Uri.EscapeDataString(series.RemoteId!), ct);
        var result = new List<Channel>();
        if (json.RootElement.ValueKind != JsonValueKind.Object || !json.RootElement.TryGetProperty("episodes", out var seasons))
            return result;
        // "episodes" is an object keyed by season, or an array of seasons.
        var lists = seasons.ValueKind == JsonValueKind.Object ? seasons.EnumerateObject().Select(p => p.Value) : Items(seasons);
        foreach (var episode in lists.SelectMany(Items))
        {
            if (Text(episode, "id") is not { } id) continue;
            var channel = new Channel
            {
                PlaylistId = playlist.Id,
                Kind = MediaKind.Episode,
                RemoteId = id,
                Name = Text(episode, "title") ?? $"Aflevering {Text(episode, "episode_num")}",
                GroupTitle = $"Seizoen {Text(episode, "season")}",
                LogoUrl = series.LogoUrl,
                Description = episode.TryGetProperty("info", out var info) ? Text(info, "plot") : null,
                StreamUrl = StreamUrl(playlist, "series", id, Text(episode, "container_extension") ?? "mp4"),
            };
            channel.Key = ChannelRepository.MakeKey(channel);
            result.Add(channel);
        }
        return result;
    }

    public static string EpgUrl(Playlist p) => $"{p.Source}/xmltv.php?{Credentials(p)}";

    async Task<JsonDocument> GetAsync(Playlist playlist, string action, CancellationToken ct)
    {
        using var http = httpFactory.CreateClient(PlaylistImporter.HttpClientName);
        using var response = await http.GetAsync($"{playlist.Source}/player_api.php?{Credentials(playlist)}{action}",
            HttpCompletionOption.ResponseHeadersRead, ct);
        response.EnsureSuccessStatusCode();
        await using var stream = await response.Content.ReadAsStreamAsync(ct);
        return await JsonDocument.ParseAsync(stream, cancellationToken: ct);
    }

    static string Credentials(Playlist p) =>
        $"username={Uri.EscapeDataString(p.Username ?? "")}&password={Uri.EscapeDataString(p.Password ?? "")}";

    static string StreamUrl(Playlist p, string type, string id, string extension) =>
        $"{p.Source}/{type}/{Uri.EscapeDataString(p.Username ?? "")}/{Uri.EscapeDataString(p.Password ?? "")}/{Uri.EscapeDataString(id)}.{Uri.EscapeDataString(extension)}";

    static IEnumerable<JsonElement> Items(JsonElement element) =>
        element.ValueKind == JsonValueKind.Array ? element.EnumerateArray() : [];

    static string? Text(JsonElement element, string name)
    {
        if (element.ValueKind != JsonValueKind.Object || !element.TryGetProperty(name, out var value)) return null;
        var text = value.ValueKind switch
        {
            JsonValueKind.String => value.GetString(),
            JsonValueKind.Number => value.GetRawText(),
            JsonValueKind.True => "1",
            _ => null,
        };
        return string.IsNullOrWhiteSpace(text) ? null : text.Trim();
    }
}
