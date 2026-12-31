using System.Text.RegularExpressions;

namespace Kijkluik.Core;

public record M3uResult(List<Channel> Channels, string? EpgUrl);

public static partial class M3uParser
{
    static readonly string[] StreamSchemes = ["http", "https", "rtsp", "rtmp", "rtp", "udp"];
    static readonly string[] FileExtensions = [".mp4", ".mkv", ".avi", ".mov", ".m4v", ".webm"];

    [GeneratedRegex("""([A-Za-z0-9_-]+)="([^"]*)"|(,)""")] private static partial Regex Tokens();
    [GeneratedRegex(@"\bS\d{1,2}\s*E\d{1,3}\b", RegexOptions.IgnoreCase)] private static partial Regex EpisodeCode();

    public static async Task<M3uResult> ParseAsync(TextReader reader, CancellationToken ct = default)
    {
        var channels = new List<Channel>();
        string? epgUrl = null, group = null;
        Channel? pending = null;

        while (await reader.ReadLineAsync(ct) is { } raw)
        {
            var line = raw.Trim().TrimStart('\uFEFF');
            if (line.StartsWith("#EXTM3U", StringComparison.OrdinalIgnoreCase))
            {
                var (attributes, _) = ParseAttributes(line);
                // Some providers list several guides separated by commas; the first one is used.
                epgUrl = HttpUrlOrNull((attributes.GetValueOrDefault("x-tvg-url") ?? attributes.GetValueOrDefault("url-tvg"))?.Split(',')[0]);
            }
            else if (line.StartsWith("#EXTINF:", StringComparison.OrdinalIgnoreCase))
            {
                var (attributes, name) = ParseAttributes(line);
                pending = new Channel
                {
                    Name = name != "" ? name : attributes.GetValueOrDefault("tvg-name") ?? "",
                    GroupTitle = attributes.GetValueOrDefault("group-title")?.Trim() ?? "",
                    LogoUrl = HttpUrlOrNull(attributes.GetValueOrDefault("tvg-logo")),
                    TvgId = attributes.GetValueOrDefault("tvg-id")?.Trim(),
                };
            }
            else if (line.StartsWith("#EXTGRP:", StringComparison.OrdinalIgnoreCase))
                group = line[8..].Trim();
            else if (line.StartsWith("#EXT-X-", StringComparison.OrdinalIgnoreCase))
                throw new FormatException("Dit is één losse stream, geen afspeellijst met zenders.");
            else if (line != "" && line[0] != '#')
            {
                // The list is untrusted: only network streams, never file:// or VLC's own access schemes.
                if (Uri.TryCreate(line, UriKind.Absolute, out var url) && StreamSchemes.Contains(url.Scheme))
                {
                    pending ??= new Channel();
                    pending.StreamUrl = line;
                    if (pending.Name == "") pending.Name = Uri.UnescapeDataString(url.Segments[^1]);
                    if (pending.GroupTitle == "") pending.GroupTitle = group ?? "";
                    pending.Kind = Classify(url, pending.Name);
                    channels.Add(pending);
                }
                pending = null;
                group = null;
            }
        }
        return new(channels, epgUrl);
    }

    static MediaKind Classify(Uri url, string name)
    {
        var path = url.AbsolutePath.ToLowerInvariant();
        var isFile = FileExtensions.Any(path.EndsWith);
        if (path.StartsWith("/series/") || (isFile && EpisodeCode().IsMatch(name))) return MediaKind.Series;
        return path.StartsWith("/movie/") || isFile ? MediaKind.Movie : MediaKind.Live;
    }

    /// <summary>The name follows the first comma outside quotes.</summary>
    static (Dictionary<string, string> Attributes, string Name) ParseAttributes(string line)
    {
        var attributes = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (Match token in Tokens().Matches(line))
        {
            if (token.Groups[3].Success) return (attributes, line[(token.Index + 1)..].Trim());
            attributes[token.Groups[1].Value] = token.Groups[2].Value;
        }
        return (attributes, "");
    }

    internal static string? HttpUrlOrNull(string? text) =>
        Uri.TryCreate(text?.Trim(), UriKind.Absolute, out var url) && url.Scheme is "http" or "https" ? url.AbsoluteUri : null;
}
