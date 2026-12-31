using SQLite;

namespace Kijkluik.Core;

public enum MediaKind { Live, Movie, Series, Episode }

public enum PlaylistKind { M3u, Xtream }

public class Profile
{
    [PrimaryKey, AutoIncrement] public int Id { get; set; }
    public string Name { get; set; } = "";
}

public class Playlist
{
    [PrimaryKey, AutoIncrement] public int Id { get; set; }
    public string Name { get; set; } = "";
    public PlaylistKind Kind { get; set; }

    /// <summary>M3U: http(s) URL or local file path. Xtream: server address.</summary>
    public string Source { get; set; } = "";
    public string? Username { get; set; }
    // shortcut: plain text in app-private storage, move to SecureStorage if the database is ever synced or exported
    public string? Password { get; set; }
    public string? EpgUrl { get; set; }
    public DateTime? RefreshedUtc { get; set; }
    public DateTime? EpgRefreshedUtc { get; set; }
}

/// <summary>A live channel, film, series or episode.</summary>
public class Channel
{
    [PrimaryKey, AutoIncrement] public int Id { get; set; }
    [Indexed("IX_Channel_Name", 1), Indexed("IX_Channel_Group", 1)] public int PlaylistId { get; set; }
    [Indexed("IX_Channel_Name", 2), Indexed("IX_Channel_Group", 2)] public MediaKind Kind { get; set; }
    [Indexed("IX_Channel_Name", 3)] public string SearchName { get; set; } = "";
    [Indexed("IX_Channel_Group", 3)] public string GroupTitle { get; set; } = "";

    /// <summary>Survives a playlist refresh, unlike Id. Favorites and progress refer to it.</summary>
    [Indexed] public string Key { get; set; } = "";
    public string Name { get; set; } = "";
    public string? LogoUrl { get; set; }

    /// <summary>Empty for an Xtream series: its episodes are fetched when it is opened.</summary>
    public string StreamUrl { get; set; } = "";
    public string? TvgId { get; set; }
    public string? RemoteId { get; set; }
    public string? Description { get; set; }
}

public class EpgProgram
{
    [PrimaryKey, AutoIncrement] public int Id { get; set; }
    [Indexed("IX_Epg", 1)] public int PlaylistId { get; set; }
    /// <summary>Lower-case XMLTV channel id.</summary>
    [Indexed("IX_Epg", 2)] public string TvgId { get; set; } = "";
    [Indexed("IX_Epg", 3)] public DateTime StartUtc { get; set; }
    public DateTime EndUtc { get; set; }
    public string Title { get; set; } = "";
    public string? Description { get; set; }
}

public class Favorite
{
    [PrimaryKey, AutoIncrement] public int Id { get; set; }
    [Indexed("IX_Favorite", 1, Unique = true)] public int ProfileId { get; set; }
    [Indexed("IX_Favorite", 2, Unique = true)] public string ItemKey { get; set; } = "";
}

public class WatchProgress
{
    [PrimaryKey, AutoIncrement] public int Id { get; set; }
    [Indexed("IX_Progress", 1, Unique = true)] public int ProfileId { get; set; }
    [Indexed("IX_Progress", 2, Unique = true)] public string ItemKey { get; set; } = "";
    public long PositionMs { get; set; }
    public long DurationMs { get; set; }
    public DateTime LastWatchedUtc { get; set; }

    /// <summary>Where to resume. The last 5% counts as finished, so it starts over.</summary>
    [Ignore] public long ResumeMs => DurationMs > 0 && PositionMs < DurationMs * 0.95 ? PositionMs : 0;
}
