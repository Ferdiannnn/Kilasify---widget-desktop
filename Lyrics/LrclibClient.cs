using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Reflection;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using Kilasify.Media;

namespace Kilasify.Lyrics;

internal sealed record LyricsQuery(Track Track, int? DurationSeconds)
{
    public static LyricsQuery? From(Playback? playback)
    {
        if (playback is null || string.IsNullOrWhiteSpace(playback.Track.Artist))
            return null;

        var seconds = Math.Round(playback.Duration?.TotalSeconds ?? 0);
        return new LyricsQuery(playback.Track, seconds is >= 1 and <= 3600 ? (int)seconds : null);
    }
}

internal sealed record OnlineLyric(TimedLyrics? Timed, string? Plain, bool Instrumental = false);

internal sealed class LyricsRetryLater(DateTimeOffset retryAt) : Exception
{
    public DateTimeOffset RetryAt { get; } = retryAt;
}

internal sealed class LrclibClient(HttpClient? client = null)
{
    private static readonly HttpClient DefaultClient = new(new HttpClientHandler { AllowAutoRedirect = false })
    {
        BaseAddress = new Uri("https://lrclib.net/"),
        Timeout = TimeSpan.FromSeconds(8),
        MaxResponseContentBufferSize = 2 * 1024 * 1024
    };
    private static readonly string UserAgent = CreateUserAgent();
    private readonly HttpClient _client = client ?? DefaultClient;
    private readonly SemaphoreSlim _requests = new(1, 1);
    private DateTimeOffset _nextRequest;
    private DateTimeOffset _retryAt;

    public async Task<OnlineLyric?> FindAsync(LyricsQuery query, CancellationToken cancellation)
    {
        var track = query.Track;
        var parameters = $"track_name={Uri.EscapeDataString(track.Title)}&artist_name={Uri.EscapeDataString(track.Artist)}";
        OnlineLyric? exactLyric = null;

        if (query.DurationSeconds is not null || track.Album.Length > 0)
        {
            var signature = parameters;
            if (track.Album.Length > 0)
                signature += $"&album_name={Uri.EscapeDataString(track.Album)}";
            if (query.DurationSeconds is { } seconds)
                signature += "&duration=" + seconds.ToString(CultureInfo.InvariantCulture);

            using var exact = await GetAsync("api/get?" + signature, cancellation);
            if (exact is not null)
                exactLyric = MatchLyrics([exact.RootElement], query);
            if (exactLyric is { Timed: not null } or { Instrumental: true })
                return exactLyric;
        }

        using var search = await GetAsync("api/search?" + parameters, cancellation);
        if (search is null)
            return exactLyric;

        var candidate = MatchLyrics(search.RootElement.EnumerateArray(), query);
        return candidate?.Timed is not null ? candidate : exactLyric ?? candidate;
    }

    private async Task<JsonDocument?> GetAsync(string path, CancellationToken cancellation)
    {
        await _requests.WaitAsync(cancellation);
        try
        {
            var now = DateTimeOffset.UtcNow;
            if (_retryAt > now)
                throw new LyricsRetryLater(_retryAt);

            if (_nextRequest > now)
                await Task.Delay(_nextRequest - now, cancellation);

            using var request = new HttpRequestMessage(HttpMethod.Get, path);
            request.Headers.UserAgent.ParseAdd(UserAgent);
            request.Headers.Accept.ParseAdd("application/json");
            using var response = await _client.SendAsync(request, cancellation);
            if (response.StatusCode is HttpStatusCode.TooManyRequests or HttpStatusCode.ServiceUnavailable)
            {
                now = DateTimeOffset.UtcNow;
                var delay = response.Headers.RetryAfter?.Delta ?? (response.Headers.RetryAfter?.Date - now)
                    ?? TimeSpan.FromSeconds(45);
                var seconds = Math.Max(1, delay.TotalSeconds);
                _retryAt = now.AddSeconds(seconds + Random.Shared.NextDouble() * Math.Min(5, seconds * 0.2));
                throw new LyricsRetryLater(_retryAt);
            }

            if (response.StatusCode == HttpStatusCode.NotFound)
                return null;

            response.EnsureSuccessStatusCode();
            if (response.Content.Headers.ContentType?.MediaType != "application/json")
                throw new JsonException("LRCLIB returned a non-JSON response.");

            await using var stream = await response.Content.ReadAsStreamAsync(cancellation);
            return await JsonDocument.ParseAsync(stream, cancellationToken: cancellation);
        }
        finally
        {
            _nextRequest = DateTimeOffset.UtcNow.AddMilliseconds(450);
            _requests.Release();
        }
    }

    private static OnlineLyric? MatchLyrics(IEnumerable<JsonElement> records, LyricsQuery query)
    {
        var candidates = records.Where(record => SameName(Value(record, "trackName"), query.Track.Title)
                                                && SameName(Value(record, "artistName"), query.Track.Artist));
        if (query.DurationSeconds is { } duration)
        {
            candidates = candidates.Where(record => Math.Abs(Duration(record) - duration) <= 2.5)
                .OrderByDescending(record => SameName(Value(record, "albumName"), query.Track.Album))
                .ThenBy(record => Math.Abs(Duration(record) - duration));
        }
        else if (query.Track.Album.Length > 0)
        {
            candidates = candidates.Where(record => SameName(Value(record, "albumName"), query.Track.Album));
        }
        else
        {
            var unique = candidates.Take(2).ToArray();
            if (unique.Length != 1)
                return null;
            candidates = unique;
        }

        OnlineLyric? plain = null;
        foreach (var record in candidates)
        {
            var synced = Value(record, "syncedLyrics");
            var hasWords = record.TryGetProperty("hasWordSync", out var wordSync) && wordSync.ValueKind == JsonValueKind.True;
            if ((hasWords || string.IsNullOrWhiteSpace(synced)) && Value(record, "lyricsfile") is { Length: > 0 } yaml
                && Lyricsfile.Read(yaml) is { } timed)
            {
                return new OnlineLyric(timed, null);
            }

            if (synced is { Length: > 0 })
            {
                try
                {
                    return new OnlineLyric(LrcLyrics.Parse(synced), null);
                }
                catch (FormatException)
                {
                    // A record may still carry readable plain lyrics.
                }
            }

            if (Value(record, "plainLyrics")?.Trim() is { Length: > 0 } text)
                plain ??= new OnlineLyric(null, text);
            else if (record.TryGetProperty("instrumental", out var instrumental) && instrumental.ValueKind == JsonValueKind.True)
                plain ??= new OnlineLyric(null, null, Instrumental: true);
        }

        return plain;
    }

    private static bool SameName(string? left, string right) => left is not null
        && string.Equals(left.Trim().Normalize(), right.Trim().Normalize(), StringComparison.OrdinalIgnoreCase);

    private static string? Value(JsonElement record, string name) =>
        record.TryGetProperty(name, out var item) && item.ValueKind == JsonValueKind.String ? item.GetString() : null;

    private static double Duration(JsonElement record) =>
        record.TryGetProperty("duration", out var item) && item.ValueKind == JsonValueKind.Number && item.TryGetDouble(out var value)
            ? value : double.PositiveInfinity;

    private static string CreateUserAgent()
    {
        var assembly = typeof(LrclibClient).Assembly;
        var name = $"Kilasify/{assembly.GetName().Version?.ToString(3) ?? "0.4.2"}";
        var contact = assembly.GetCustomAttributes<AssemblyMetadataAttribute>()
            .FirstOrDefault(attribute => attribute.Key == "LrclibContact")?.Value;
        return string.IsNullOrWhiteSpace(contact) ? name : $"{name} (+{contact})";
    }
}
