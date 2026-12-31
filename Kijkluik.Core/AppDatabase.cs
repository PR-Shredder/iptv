using SQLite;

namespace Kijkluik.Core;

public sealed class AppDatabase
{
    readonly Lazy<Task<SQLiteAsyncConnection>> _connection;

    public AppDatabase(string path) => _connection = new(() => OpenAsync(path));

    public Task<SQLiteAsyncConnection> GetAsync() => _connection.Value;

    static async Task<SQLiteAsyncConnection> OpenAsync(string path)
    {
        var db = new SQLiteAsyncConnection(path);
        await db.EnableWriteAheadLoggingAsync();
        await db.CreateTablesAsync(CreateFlags.None,
            typeof(Profile), typeof(Playlist), typeof(Channel), typeof(EpgProgram), typeof(Favorite), typeof(WatchProgress));
        if (await db.Table<Profile>().CountAsync() == 0)
            await db.InsertAsync(new Profile { Name = "Ik" });
        return db;
    }
}
