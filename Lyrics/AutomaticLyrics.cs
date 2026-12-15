using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace Kilasify.Lyrics;

internal enum LyricsStatus { Idle, Searching, Found, Missing, Offline, Delayed }

internal sealed class AutomaticLyrics(LrclibClient client)
{
    private readonly Dictionary<LyricsQuery, CacheEntry> _cache = new();
    private LyricsQuery? _query;
    private CancellationTokenSource? _pending;
    private DateTimeOffset _refreshAt;

    public event Action? Changed;
    public OnlineLyric? Result { get; private set; }
    public LyricsStatus Status { get; private set; }

    public void Update(LyricsQuery? query)
    {
        var now = DateTimeOffset.UtcNow;
        if (query == _query && (query is null || _pending is not null || now < _refreshAt))
            return;

        _pending?.Cancel();
        _pending = null;
        _query = query;
        if (query is null)
        {
            Publish(LyricsStatus.Idle, null, default);
            return;
        }

        if (_cache.TryGetValue(query, out var cached) && now < cached.ExpiresAt)
        {
            Publish(cached.Result is null ? LyricsStatus.Missing : LyricsStatus.Found, cached.Result, cached.ExpiresAt);
            return;
        }

        var request = new CancellationTokenSource();
        _pending = request;
        Publish(LyricsStatus.Searching, null, default);
        _ = LookupAsync(query, request);
    }

    private async Task LookupAsync(LyricsQuery query, CancellationTokenSource request)
    {
        try
        {
            await Task.Delay(400, request.Token);
            var result = await client.FindAsync(query, request.Token);
            if (_pending != request)
                return;

            var expiry = DateTimeOffset.UtcNow.AddMinutes(result is null ? 5 : 480);
            if (_cache.Count >= 128)
                _cache.Remove(_cache.MinBy(entry => entry.Value.ExpiresAt).Key);
            _cache[query] = new CacheEntry(result, expiry);
            Publish(result is null ? LyricsStatus.Missing : LyricsStatus.Found, result, expiry);
        }
        catch (OperationCanceledException) when (request.IsCancellationRequested) { }
        catch (LyricsRetryLater error)
        {
            if (_pending == request)
                Publish(LyricsStatus.Delayed, null, error.RetryAt);
        }
        catch (Exception error) when (error is HttpRequestException or OperationCanceledException
            or IOException or JsonException or InvalidOperationException)
        {
            Debug.WriteLine(error);
            if (_pending == request)
                Publish(LyricsStatus.Offline, null, DateTimeOffset.UtcNow.AddSeconds(45));
        }
        finally
        {
            if (_pending == request)
                _pending = null;
            request.Dispose();
        }
    }

    private void Publish(LyricsStatus status, OnlineLyric? result, DateTimeOffset refreshAt)
    {
        Status = status;
        Result = result;
        _refreshAt = refreshAt;
        Changed?.Invoke();
    }

    private sealed record CacheEntry(OnlineLyric? Result, DateTimeOffset ExpiresAt);
}
