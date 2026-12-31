using System.Globalization;
using System.Text;

namespace Kijkluik.Core;

public class ProfileRepository(AppDatabase database)
{
    public async Task<List<Profile>> GetAllAsync() =>
        await (await database.GetAsync()).Table<Profile>().OrderBy(p => p.Id).ToListAsync();

    public async Task AddAsync(Profile profile) => await (await database.GetAsync()).InsertAsync(profile);

    public async Task DeleteAsync(Profile profile) =>
        await (await database.GetAsync()).RunInTransactionAsync(c =>
        {
            c.Execute("DELETE FROM Favorite WHERE ProfileId=?", profile.Id);
            c.Execute("DELETE FROM WatchProgress WHERE ProfileId=?", profile.Id);
            c.Delete(profile);
        });
}

public class PlaylistRepository(AppDatabase database)
{
    public async Task<List<Playlist>> GetAllAsync() =>
        await (await database.GetAsync()).Table<Playlist>().OrderBy(p => p.Id).ToListAsync();

    /// <summary>Stores the playlist and replaces all its channels, or changes nothing at all.</summary>
    public async Task SaveAsync(Playlist playlist, IReadOnlyList<Channel> channels) =>
        await (await database.GetAsync()).RunInTransactionAsync(c =>
        {
            if (playlist.Id == 0) c.Insert(playlist);
            else c.Update(playlist);
            foreach (var channel in channels)
            {
                channel.PlaylistId = playlist.Id;
                channel.Key = ChannelRepository.MakeKey(channel);
                channel.SearchName = ChannelRepository.Normalize(channel.Name);
            }
            c.Execute("DELETE FROM Channel WHERE PlaylistId=?", playlist.Id);
            c.InsertAll(channels, runInTransaction: false);
        });

    public async Task DeleteAsync(Playlist playlist) =>
        await (await database.GetAsync()).RunInTransactionAsync(c =>
        {
            // Playlist ids are never reused (AUTOINCREMENT), and every key starts with one.
            var prefix = playlist.Id + "|";
            c.Execute("DELETE FROM Favorite WHERE substr(ItemKey,1,?)=?", prefix.Length, prefix);
            c.Execute("DELETE FROM WatchProgress WHERE substr(ItemKey,1,?)=?", prefix.Length, prefix);
            c.Execute("DELETE FROM EpgProgram WHERE PlaylistId=?", playlist.Id);
            c.Execute("DELETE FROM Channel WHERE PlaylistId=?", playlist.Id);
            c.Delete(playlist);
        });
}

public enum ChannelFilter { All, Favorites, Recent }

public record ChannelQuery(int PlaylistId, int ProfileId, MediaKind Kind,
    string? Search = null, string? Group = null, ChannelFilter Filter = ChannelFilter.All);

public class ChannelRepository(AppDatabase database)
{
    public async Task<List<Channel>> FindAsync(ChannelQuery query, int offset, int limit)
    {
        var sql = new StringBuilder("SELECT c.* FROM Channel c ");
        var args = new List<object>();
        if (query.Filter != ChannelFilter.All)
        {
            sql.Append(query.Filter == ChannelFilter.Favorites
                ? "JOIN Favorite x ON x.ItemKey=c.Key AND x.ProfileId=? "
                : "JOIN WatchProgress x ON x.ItemKey=c.Key AND x.ProfileId=? ");
            args.Add(query.ProfileId);
        }
        sql.Append("WHERE c.PlaylistId=? AND c.Kind=? ");
        args.Add(query.PlaylistId);
        args.Add(query.Kind);
        if (query.Group != null)
        {
            sql.Append("AND c.GroupTitle=? ");
            args.Add(query.Group);
        }
        var search = Normalize(query.Search ?? "");
        if (search != "")
        {
            sql.Append("AND instr(c.SearchName,?)>0 ");
            args.Add(search);
        }
        // Without a search the provider's own order is kept.
        sql.Append(query.Filter == ChannelFilter.Recent ? "ORDER BY x.LastWatchedUtc DESC, c.Id "
            : search != "" ? "ORDER BY c.SearchName, c.Id " : "ORDER BY c.Id ");
        sql.Append("LIMIT ? OFFSET ?");
        args.Add(limit);
        args.Add(offset);
        return await (await database.GetAsync()).QueryAsync<Channel>(sql.ToString(), args.ToArray());
    }

    public async Task<List<string>> GetGroupsAsync(int playlistId, MediaKind kind) =>
        await (await database.GetAsync()).QueryScalarsAsync<string>(
            "SELECT DISTINCT GroupTitle FROM Channel WHERE PlaylistId=? AND Kind=? AND GroupTitle<>'' ORDER BY GroupTitle", playlistId, kind);

    /// <summary>Live channels that have at least one programme in the guide.</summary>
    public async Task<List<Channel>> GetWithGuideAsync(int playlistId) =>
        await (await database.GetAsync()).QueryAsync<Channel>(
            "SELECT * FROM Channel WHERE PlaylistId=? AND Kind=? AND lower(TvgId) IN (SELECT DISTINCT TvgId FROM EpgProgram WHERE PlaylistId=?) ORDER BY Id",
            playlistId, MediaKind.Live, playlistId);

    public static string MakeKey(Channel c) => $"{c.PlaylistId}|{c.Kind}|{c.RemoteId ?? c.StreamUrl}";

    /// <summary>Lower case without accents, so "cafe" finds "Café".</summary>
    public static string Normalize(string text)
    {
        var result = new StringBuilder(text.Length);
        foreach (var ch in text.Trim().Normalize(NormalizationForm.FormD))
            if (CharUnicodeInfo.GetUnicodeCategory(ch) != UnicodeCategory.NonSpacingMark)
                result.Append(char.ToLowerInvariant(ch));
        return result.ToString();
    }
}

public class EpgRepository(AppDatabase database)
{
    public async Task<HashSet<string>> GetWantedIdsAsync(int playlistId) =>
        (await (await database.GetAsync()).QueryScalarsAsync<string>(
            "SELECT DISTINCT TvgId FROM Channel WHERE PlaylistId=? AND Kind=? AND TvgId<>''", playlistId, MediaKind.Live))
        .Select(id => id.ToLowerInvariant()).ToHashSet();

    public async Task ReplaceAsync(Playlist playlist, IReadOnlyList<EpgProgram> programs) =>
        await (await database.GetAsync()).RunInTransactionAsync(c =>
        {
            foreach (var program in programs) program.PlaylistId = playlist.Id;
            c.Execute("DELETE FROM EpgProgram WHERE PlaylistId=?", playlist.Id);
            c.InsertAll(programs, runInTransaction: false);
            c.Update(playlist);
        });

    public async Task<Dictionary<string, EpgProgram>> GetCurrentAsync(int playlistId, DateTime utcNow)
    {
        var programs = await (await database.GetAsync()).Table<EpgProgram>()
            .Where(p => p.PlaylistId == playlistId && p.StartUtc <= utcNow && p.EndUtc > utcNow).ToListAsync();
        return programs.GroupBy(p => p.TvgId).ToDictionary(g => g.Key, g => g.First());
    }

    public async Task<List<EpgProgram>> GetBetweenAsync(int playlistId, string tvgId, DateTime fromUtc, DateTime toUtc)
    {
        tvgId = tvgId.ToLowerInvariant();
        return await (await database.GetAsync()).Table<EpgProgram>()
            .Where(p => p.PlaylistId == playlistId && p.TvgId == tvgId && p.StartUtc < toUtc && p.EndUtc > fromUtc)
            .OrderBy(p => p.StartUtc).ToListAsync();
    }
}

public class FavoriteRepository(AppDatabase database)
{
    public async Task<HashSet<string>> GetKeysAsync(int profileId) =>
        (await (await database.GetAsync()).QueryScalarsAsync<string>("SELECT ItemKey FROM Favorite WHERE ProfileId=?", profileId)).ToHashSet();

    public async Task SetAsync(int profileId, string itemKey, bool favorite) =>
        await (await database.GetAsync()).ExecuteAsync(favorite
            ? "INSERT OR IGNORE INTO Favorite (ProfileId, ItemKey) VALUES (?,?)"
            : "DELETE FROM Favorite WHERE ProfileId=? AND ItemKey=?", profileId, itemKey);
}

public class WatchProgressRepository(AppDatabase database)
{
    public async Task<WatchProgress?> GetAsync(int profileId, string itemKey) =>
        await (await database.GetAsync()).Table<WatchProgress>()
            .FirstOrDefaultAsync(p => p.ProfileId == profileId && p.ItemKey == itemKey);

    public async Task SaveAsync(int profileId, string itemKey, long positionMs, long durationMs) =>
        await (await database.GetAsync()).ExecuteAsync(
            "INSERT OR REPLACE INTO WatchProgress (ProfileId, ItemKey, PositionMs, DurationMs, LastWatchedUtc) VALUES (?,?,?,?,?)",
            profileId, itemKey, positionMs, durationMs, DateTime.UtcNow);
}
