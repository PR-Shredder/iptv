using System.IO.Compression;
using System.IO.Pipelines;

namespace Kijkluik.Core;

/// <summary>Fetches playlists and guides and stores them. A failed fetch leaves the stored data untouched.</summary>
public class PlaylistImporter(IHttpClientFactory httpFactory, XtreamClient xtream, PlaylistRepository playlists, EpgRepository epg)
{
    public const string HttpClientName = "kijkluik";

    /// <summary>Validates an address typed by the user; "server.nl:8080" becomes "http://server.nl:8080".</summary>
    public static string NormalizeUrl(string text)
    {
        text = text.Trim().TrimEnd('/');
        if (!text.Contains("://")) text = "http://" + text;
        return M3uParser.HttpUrlOrNull(text) != null ? text : throw new FormatException("Dit is geen geldig http- of https-adres.");
    }

    /// <summary>Adds a new playlist or refreshes an existing one. Returns the number of items.</summary>
    public async Task<int> ImportAsync(Playlist playlist, CancellationToken ct = default)
    {
        List<Channel> channels;
        if (playlist.Kind == PlaylistKind.Xtream)
        {
            channels = await xtream.GetAllAsync(playlist, ct);
            playlist.EpgUrl ??= XtreamClient.EpgUrl(playlist);
        }
        else
        {
            await using var stream = await OpenAsync(playlist.Source, ct);
            using var reader = new StreamReader(stream);
            var parsed = await M3uParser.ParseAsync(reader, ct);
            channels = parsed.Channels;
            playlist.EpgUrl ??= parsed.EpgUrl;
        }
        if (channels.Count == 0) throw new FormatException("Er zijn geen zenders of video's gevonden in deze afspeellijst.");
        playlist.RefreshedUtc = DateTime.UtcNow;
        await playlists.SaveAsync(playlist, channels);
        return channels.Count;
    }

    /// <summary>Loads yesterday up to three days ahead. Returns the number of programmes, 0 when there is no guide.</summary>
    public async Task<int> ImportEpgAsync(Playlist playlist, CancellationToken ct = default)
    {
        if (playlist.EpgUrl == null) return 0;
        var wanted = await epg.GetWantedIdsAsync(playlist.Id);
        if (wanted.Count == 0) return 0;
        await using var stream = await OpenAsync(playlist.EpgUrl, ct);
        var today = DateTime.UtcNow.Date;
        var programs = await XmltvParser.ParseAsync(stream, wanted, today.AddDays(-1), today.AddDays(4), ct);
        if (programs.Count == 0) return 0;
        playlist.EpgRefreshedUtc = DateTime.UtcNow;
        await epg.ReplaceAsync(playlist, programs);
        return programs.Count;
    }

    async Task<Stream> OpenAsync(string source, CancellationToken ct)
    {
        Stream stream;
        if (M3uParser.HttpUrlOrNull(source) != null)
        {
            var http = httpFactory.CreateClient(HttpClientName);
            var response = await http.GetAsync(source, HttpCompletionOption.ResponseHeadersRead, ct);
            response.EnsureSuccessStatusCode();
            stream = await response.Content.ReadAsStreamAsync(ct);
        }
        else stream = File.OpenRead(source);

        // Guides are often served as a .gz file without a Content-Encoding header, so look at the first bytes.
        var pipe = PipeReader.Create(stream);
        var start = await pipe.ReadAtLeastAsync(2, ct);
        var isGzip = start.Buffer.Length >= 2 && start.Buffer.FirstSpan is [0x1f, 0x8b, ..];
        pipe.AdvanceTo(start.Buffer.Start);
        return isGzip ? new GZipStream(pipe.AsStream(), CompressionMode.Decompress) : pipe.AsStream();
    }
}
