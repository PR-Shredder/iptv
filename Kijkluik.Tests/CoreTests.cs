using System.IO.Compression;
using System.Net;
using System.Text;
using Kijkluik.Core;

namespace Kijkluik.Tests;

public sealed class CoreTests : IDisposable
{
    readonly string _dir = Directory.CreateTempSubdirectory("kijkluik").FullName;
    readonly FakeHttp _http = new();
    readonly AppDatabase _db;
    readonly PlaylistRepository _playlists;
    readonly ChannelRepository _channels;
    readonly EpgRepository _epg;
    readonly PlaylistImporter _importer;

    public CoreTests()
    {
        _db = new(Path.Combine(_dir, "test.db3"));
        _playlists = new(_db);
        _channels = new(_db);
        _epg = new(_db);
        _importer = new(_http, new XtreamClient(_http), _playlists, _epg);
    }

    public void Dispose()
    {
        _db.GetAsync().Result.CloseAsync().Wait();
        Directory.Delete(_dir, true);
    }

    const string M3u = """
        #EXTM3U x-tvg-url="http://epg.test/gids.xml.gz,http://epg.test/b.xml"
        #EXTINF:-1 tvg-id="een.nl" tvg-logo="http://img.test/1.png" group-title="Nieuws, sport",Café Eén, extra
        #EXTVLCOPT:network-caching=1000
        http://tv.test/live/1.m3u8
        #EXTINF:-1 tvg-logo="file:///etc/passwd",Camera
        #EXTGRP:Buiten
        rtsp://cam.test/stream
        #EXTINF:-1,Kwaad
        file:///etc/passwd
        #EXTINF:5400,Film Zonder Naam
        http://tv.test/movie/a/b/9.mkv
        #EXTINF:0,Serie S01 E02
        http://tv.test/x/10.mp4

        """;

    [Fact]
    public async Task Parses_m3u()
    {
        var result = await M3uParser.ParseAsync(new StringReader(M3u.ReplaceLineEndings("\r\n")));
        Assert.Equal("http://epg.test/gids.xml.gz", result.EpgUrl);
        Assert.Equal(["Café Eén, extra", "Camera", "Film Zonder Naam", "Serie S01 E02"], result.Channels.Select(c => c.Name));
        Assert.Equal([MediaKind.Live, MediaKind.Live, MediaKind.Movie, MediaKind.Series], result.Channels.Select(c => c.Kind));
        Assert.Equal(["Nieuws, sport", "Buiten", "", ""], result.Channels.Select(c => c.GroupTitle));
        Assert.Equal("een.nl", result.Channels[0].TvgId);
        Assert.Null(result.Channels[1].LogoUrl);
    }

    [Fact]
    public async Task Rejects_a_single_hls_stream() =>
        await Assert.ThrowsAsync<FormatException>(() => M3uParser.ParseAsync(new StringReader("#EXTM3U\n#EXT-X-VERSION:3\nseg.ts")));

    [Theory]
    [InlineData("20260131203000 +0100", "2026-01-31T19:30:00Z")]
    [InlineData("202601312030", "2026-01-31T20:30:00Z")]
    [InlineData("onzin", null)]
    public void Parses_xmltv_time(string text, string? expected) =>
        Assert.Equal(expected == null ? null : DateTimeOffset.Parse(expected).UtcDateTime, XmltvParser.ParseTime(text));

    [Fact]
    public async Task Imports_searches_and_keeps_favorites_after_refresh()
    {
        var playlist = await ImportM3uAsync();
        var query = new ChannelQuery(playlist.Id, 1, MediaKind.Live);
        var channel = Assert.Single(await _channels.FindAsync(query with { Search = "CAFE een" }, 0, 10));
        Assert.Equal("Camera", Assert.Single(await _channels.FindAsync(query with { Group = "Buiten" }, 0, 10)).Name);
        Assert.Equal(["Buiten", "Nieuws, sport"], await _channels.GetGroupsAsync(playlist.Id, MediaKind.Live));

        var favorites = new FavoriteRepository(_db);
        await favorites.SetAsync(1, channel.Key, true);
        await favorites.SetAsync(1, channel.Key, true);
        await _importer.ImportAsync(playlist);
        Assert.Equal(channel.Name, Assert.Single(await _channels.FindAsync(query with { Filter = ChannelFilter.Favorites }, 0, 10)).Name);
        Assert.Empty(await _channels.FindAsync(query with { Filter = ChannelFilter.Favorites, ProfileId = 2 }, 0, 10));

        await _playlists.DeleteAsync(playlist);
        Assert.Empty(await favorites.GetKeysAsync(1));
        Assert.Empty(await _channels.FindAsync(query, 0, 10));
    }

    [Fact]
    public async Task Failed_refresh_keeps_channels()
    {
        var playlist = await ImportM3uAsync();
        _http.Pages["http://tv.test/lijst.m3u"] = "<html>storing</html>"u8.ToArray();
        await Assert.ThrowsAsync<FormatException>(() => _importer.ImportAsync(playlist));
        _http.Pages.Remove("http://tv.test/lijst.m3u");
        await Assert.ThrowsAsync<HttpRequestException>(() => _importer.ImportAsync(playlist));
        Assert.Equal(2, (await _channels.FindAsync(new(playlist.Id, 1, MediaKind.Live), 0, 10)).Count);
    }

    [Fact]
    public async Task Imports_gzipped_guide()
    {
        var playlist = await ImportM3uAsync();
        var now = DateTime.UtcNow;
        string T(int hours) => now.AddHours(hours).ToString("yyyyMMddHHmmss") + " +0000";
        using var buffer = new MemoryStream();
        await using (var gzip = new GZipStream(buffer, CompressionMode.Compress, true))
            await gzip.WriteAsync(Encoding.UTF8.GetBytes($"""
                <?xml version="1.0" encoding="UTF-8"?><!DOCTYPE tv SYSTEM "xmltv.dtd">
                <tv><channel id="EEN.nl"><display-name>Een</display-name></channel>
                <programme start="{T(-1)}" stop="{T(1)}" channel="EEN.nl"><title lang="nl">Journaal &amp; weer</title><sub-title>x</sub-title><desc>Uitleg</desc><credits><actor>A</actor></credits></programme>
                <programme start="{T(1)}" stop="{T(2)}" channel="EEN.nl"><title>Straks</title></programme>
                <programme start="{T(-1)}" stop="{T(1)}" channel="onbekend"><title>Nee</title></programme>
                <programme start="{T(500)}" stop="{T(501)}" channel="EEN.nl"><title>Te ver</title></programme></tv>
                """));
        _http.Pages["http://epg.test/gids.xml.gz"] = buffer.ToArray();

        Assert.Equal(2, await _importer.ImportEpgAsync(playlist));
        var current = await _epg.GetCurrentAsync(playlist.Id, now);
        Assert.Equal(("Journaal & weer", "Uitleg"), (current["een.nl"].Title, current["een.nl"].Description));
        Assert.Equal(2, (await _epg.GetBetweenAsync(playlist.Id, "een.NL", now.AddDays(-1), now.AddDays(1))).Count);
        Assert.Equal("Café Eén, extra", Assert.Single(await _channels.GetWithGuideAsync(playlist.Id)).Name);
    }

    [Fact]
    public async Task Xtream_login_channels_and_episodes()
    {
        const string api = "http://x.test:80/player_api.php?username=jan&password=p%26w";
        void Page(string action, string json) => _http.Pages[api + action] = Encoding.UTF8.GetBytes(json);
        Page("", """{"user_info":{"auth":1,"status":"Active"}}""");
        Page("&action=get_live_categories", """[{"category_id":"3","category_name":"Sport"}]""");
        Page("&action=get_live_streams", """[{"stream_id":7,"name":"Sport 1","category_id":3,"epg_channel_id":null}]""");
        Page("&action=get_vod_categories", "[]");
        Page("&action=get_vod_streams", """[{"stream_id":"8","name":"Film","container_extension":"mkv"}]""");
        Page("&action=get_series_categories", "{}");
        Page("&action=get_series", """[{"series_id":9,"name":"Serie","plot":"Verhaal"}]""");
        Page("&action=get_series_info&series_id=9", """{"episodes":{"1":[{"id":"90","title":"Begin","season":1,"container_extension":"mp4","info":[]}]}}""");
        var playlist = new Playlist { Name = "x", Kind = PlaylistKind.Xtream, Source = "http://x.test:80", Username = "jan", Password = "p&w" };

        Assert.Equal(3, await _importer.ImportAsync(playlist));
        var live = Assert.Single(await _channels.FindAsync(new(playlist.Id, 1, MediaKind.Live), 0, 10));
        Assert.Equal(("Sport", "http://x.test:80/live/jan/p%26w/7.m3u8"), (live.GroupTitle, live.StreamUrl));
        var series = Assert.Single(await _channels.FindAsync(new(playlist.Id, 1, MediaKind.Series), 0, 10));
        var episode = Assert.Single(await new XtreamClient(_http).GetEpisodesAsync(playlist, series));
        Assert.Equal(("Begin", "Seizoen 1", "http://x.test:80/series/jan/p%26w/90.mp4"), (episode.Name, episode.GroupTitle, episode.StreamUrl));

        Page("", """{"user_info":{"auth":0}}""");
        await Assert.ThrowsAsync<InvalidOperationException>(() => _importer.ImportAsync(playlist));
    }

    [Fact]
    public async Task Progress_resumes_until_finished()
    {
        var progress = new WatchProgressRepository(_db);
        await progress.SaveAsync(1, "a", 5000, 10000);
        Assert.Equal(5000, (await progress.GetAsync(1, "a"))!.ResumeMs);
        await progress.SaveAsync(1, "a", 9900, 10000);
        Assert.Equal(0, (await progress.GetAsync(1, "a"))!.ResumeMs);
        Assert.Null(await progress.GetAsync(2, "a"));
    }

    [Fact]
    public async Task Searches_50000_channels_quickly()
    {
        var playlist = new Playlist { Name = "groot" };
        await _playlists.SaveAsync(playlist, Enumerable.Range(0, 50_000)
            .Select(i => new Channel { Name = $"Zender {i}", GroupTitle = $"Groep {i % 100}", StreamUrl = $"http://t/{i}" }).ToList());
        var watch = System.Diagnostics.Stopwatch.StartNew();
        Assert.Single(await _channels.FindAsync(new(playlist.Id, 1, MediaKind.Live, "zender 49999"), 0, 100));
        Assert.True(watch.ElapsedMilliseconds < 500, $"Zoeken duurde {watch.ElapsedMilliseconds} ms");
    }

    async Task<Playlist> ImportM3uAsync()
    {
        _http.Pages["http://tv.test/lijst.m3u"] = Encoding.UTF8.GetBytes(M3u);
        var playlist = new Playlist { Name = "test", Source = "http://tv.test/lijst.m3u" };
        Assert.Equal(4, await _importer.ImportAsync(playlist));
        return playlist;
    }

    sealed class FakeHttp : HttpMessageHandler, IHttpClientFactory
    {
        public Dictionary<string, byte[]> Pages { get; } = [];
        public HttpClient CreateClient(string name) => new(this, disposeHandler: false);
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken ct) =>
            Task.FromResult(Pages.TryGetValue(request.RequestUri!.OriginalString, out var body)
                ? new HttpResponseMessage { Content = new ByteArrayContent(body) }
                : new HttpResponseMessage(HttpStatusCode.NotFound));
    }
}
