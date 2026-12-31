using System.Globalization;
using System.Xml;

namespace Kijkluik.Core;

public static class XmltvParser
{
    /// <summary>Reads a guide as a stream and keeps only the wanted channels (lower-case ids) within the given window.</summary>
    public static async Task<List<EpgProgram>> ParseAsync(Stream stream, IReadOnlySet<string> wantedIds,
        DateTime fromUtc, DateTime toUtc, CancellationToken ct = default)
    {
        var result = new List<EpgProgram>();
        // Guides usually carry a DOCTYPE; ignoring it also rules out external entities.
        using var reader = XmlReader.Create(stream, new XmlReaderSettings
        {
            Async = true, DtdProcessing = DtdProcessing.Ignore, XmlResolver = null, IgnoreWhitespace = true, IgnoreComments = true,
        });
        while (await reader.ReadAsync())
        {
            ct.ThrowIfCancellationRequested();
            if (reader.NodeType != XmlNodeType.Element || reader.Name != "programme") continue;
            var id = reader.GetAttribute("channel")?.Trim().ToLowerInvariant() ?? "";
            if (!wantedIds.Contains(id)
                || ParseTime(reader.GetAttribute("start")) is not { } start || start >= toUtc
                || ParseTime(reader.GetAttribute("stop")) is not { } stop || stop <= fromUtc)
                continue;

            var program = new EpgProgram { TvgId = id, StartUtc = start, EndUtc = stop };
            using (var inner = reader.ReadSubtree())
            {
                await inner.ReadAsync();
                await inner.ReadAsync();
                while (!inner.EOF)
                {
                    // ReadElementContentAsString already moves to the next node.
                    if (inner.NodeType == XmlNodeType.Element && inner.Name == "title" && program.Title == "")
                        program.Title = await inner.ReadElementContentAsStringAsync();
                    else if (inner.NodeType == XmlNodeType.Element && inner.Name == "desc" && program.Description == null)
                        program.Description = await inner.ReadElementContentAsStringAsync();
                    else if (inner.NodeType == XmlNodeType.Element)
                        await inner.SkipAsync();
                    else
                        await inner.ReadAsync();
                }
            }
            result.Add(program);
        }
        return result;
    }

    /// <summary>"20260131203000 +0100"; without an offset XMLTV means UTC.</summary>
    internal static DateTime? ParseTime(string? text)
    {
        text = text?.Trim() ?? "";
        if (text.Length < 12) return null;
        var parts = text.Split(' ', 2, StringSplitOptions.RemoveEmptyEntries);
        var digits = parts[0].Length == 12 ? parts[0] + "00" : parts[0];
        var offset = parts.Length > 1 ? parts[1] : "+0000";
        return DateTimeOffset.TryParseExact(digits + offset, "yyyyMMddHHmmsszzz", CultureInfo.InvariantCulture, DateTimeStyles.None, out var time)
            ? time.UtcDateTime : null;
    }
}
