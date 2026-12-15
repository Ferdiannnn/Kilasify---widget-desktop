using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows.Media.Imaging;
using Windows.Media.Control;
using Windows.Storage.Streams;

namespace Kilasify.Media;

internal sealed record Track(string Title, string Artist, string Album);

internal sealed record Playback(
    Track Track, BitmapSource? Cover, bool IsPlaying, bool CanPlayPause, bool CanPrevious, bool CanNext,
    TimeSpan? Position, TimeSpan? Duration, DateTimeOffset UpdatedAt, double Rate)
{
    public TimeSpan? PositionAt(DateTimeOffset now)
    {
        if (Position is not { } position)
            return null;

        var seconds = position.TotalSeconds;
        if (IsPlaying && UpdatedAt >= DateTimeOffset.UnixEpoch && now > UpdatedAt)
            seconds += (now - UpdatedAt).TotalSeconds * Rate;

        return TimeSpan.FromSeconds(Math.Clamp(seconds, 0, Duration?.TotalSeconds ?? TimeSpan.MaxValue.TotalSeconds / 2));
    }
}

internal enum PlaybackAction { Previous, PlayPause, Next }

internal sealed class SpotifyMediaSource : IDisposable
{
    private readonly PlaybackClock _clock = new();
    private GlobalSystemMediaTransportControlsSessionManager? _manager;
    private GlobalSystemMediaTransportControlsSession? _session;
    private Track? _coverTrack;
    private BitmapSource? _cover;
    private DateTimeOffset _retryCoverAt;
    private bool _disposed;

    public event Action? Changed;

    public async Task<Playback?> ReadAsync()
    {
        try
        {
            if (_manager is null)
            {
                var manager = await GlobalSystemMediaTransportControlsSessionManager.RequestAsync();
                if (_disposed)
                    return null;

                _manager = manager;
                _manager.SessionsChanged += OnSessionChanged;
            }

            var current = _manager.GetCurrentSession();
            var session = IsSpotify(current) ? current : _manager.GetSessions().FirstOrDefault(IsSpotify);
            SetSession(session);
            if (session is null)
                return null;

            var media = await session.TryGetMediaPropertiesAsync();
            if (_disposed || media is null || string.IsNullOrWhiteSpace(media.Title))
                return null;

            var info = session.GetPlaybackInfo();
            var timeline = session.GetTimelineProperties();
            var track = new Track(media.Title.Trim(), media.Artist?.Trim() ?? "", media.AlbumTitle?.Trim() ?? "");
            var controls = info.Controls;
            var isPlaying = info.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing;
            var rate = info.PlaybackRate is > 0 and <= 16 ? info.PlaybackRate.Value : 1;
            TimeSpan? duration = timeline.EndTime > timeline.StartTime ? timeline.EndTime - timeline.StartTime : null;
            TimeSpan? position = duration.HasValue || timeline.Position > timeline.StartTime
                ? timeline.Position - timeline.StartTime : null;

            if (_coverTrack != track)
            {
                _coverTrack = track;
                _cover = null;
                _retryCoverAt = default;
            }

            var now = DateTimeOffset.UtcNow;
            if (_cover is null && now >= _retryCoverAt && media.Thumbnail is { } thumbnail)
            {
                _retryCoverAt = now.AddSeconds(5);
                _ = LoadCoverAsync(track, thumbnail);
            }

            var sample = new Playback(track, _cover, isPlaying,
                controls.IsPlayPauseToggleEnabled || (isPlaying ? controls.IsPauseEnabled : controls.IsPlayEnabled),
                controls.IsPreviousEnabled, controls.IsNextEnabled, position, duration, timeline.LastUpdatedTime, rate);
            return _clock.Update(sample, now);
        }
        catch (Exception error) when (IsMediaError(error))
        {
            ResetSessions();
            throw;
        }
    }

    public async Task<bool> SendAsync(PlaybackAction action)
    {
        if (_session is not { } session)
            return false;

        try
        {
            switch (action)
            {
                case PlaybackAction.Previous:
                    return await session.TrySkipPreviousAsync();
                case PlaybackAction.Next:
                    return await session.TrySkipNextAsync();
                default:
                    var info = session.GetPlaybackInfo();
                    if (info.Controls.IsPlayPauseToggleEnabled)
                        return await session.TryTogglePlayPauseAsync();
                    if (info.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing)
                        return await session.TryPauseAsync();
                    return await session.TryPlayAsync();
            }
        }
        catch (Exception error) when (IsMediaError(error))
        {
            return false;
        }
    }

    public static bool IsMediaError(Exception error) =>
        error is COMException or UnauthorizedAccessException or InvalidOperationException or OperationCanceledException;

    private static bool IsSpotify(GlobalSystemMediaTransportControlsSession? session)
    {
        var id = session?.SourceAppUserModelId;
        return id is not null && (id.StartsWith("SpotifyAB.", StringComparison.OrdinalIgnoreCase)
            || id.Equals("Spotify", StringComparison.OrdinalIgnoreCase)
            || id.EndsWith("Spotify.exe", StringComparison.OrdinalIgnoreCase));
    }

    private void OnSessionChanged(object sender, object args) => Changed?.Invoke();

    private void SetSession(GlobalSystemMediaTransportControlsSession? session)
    {
        if (ReferenceEquals(_session, session))
            return;

        try
        {
            if (_session is { } previous)
            {
                previous.TimelinePropertiesChanged -= OnSessionChanged;
                previous.PlaybackInfoChanged -= OnSessionChanged;
                previous.MediaPropertiesChanged -= OnSessionChanged;
            }
        }
        catch (Exception error) when (IsMediaError(error))
        {
            Debug.WriteLine(error);
        }

        _session = session;
        _clock.Reset();
        _coverTrack = null;
        _cover = null;
        if (session is not null)
        {
            session.TimelinePropertiesChanged += OnSessionChanged;
            session.PlaybackInfoChanged += OnSessionChanged;
            session.MediaPropertiesChanged += OnSessionChanged;
        }
    }

    private void ResetSessions()
    {
        SetSession(null);
        try
        {
            if (_manager is not null)
                _manager.SessionsChanged -= OnSessionChanged;
        }
        catch (Exception error) when (IsMediaError(error))
        {
            Debug.WriteLine(error);
        }
        _manager = null;
    }

    public void Dispose()
    {
        _disposed = true;
        ResetSessions();
    }

    private async Task LoadCoverAsync(Track track, IRandomAccessStreamReference thumbnail)
    {
        var cover = await ReadCoverAsync(thumbnail);
        if (!_disposed && track == _coverTrack && cover is not null)
        {
            _cover = cover;
            Changed?.Invoke();
        }
    }

    private static async Task<BitmapSource?> ReadCoverAsync(IRandomAccessStreamReference thumbnail)
    {
        try
        {
            using var source = await thumbnail.OpenReadAsync();
            using var stream = source.AsStreamForRead();
            var image = new BitmapImage();
            image.BeginInit();
            image.CacheOption = BitmapCacheOption.OnLoad;
            image.DecodePixelWidth = 128;
            image.StreamSource = stream;
            image.EndInit();
            image.Freeze();
            return image;
        }
        catch (Exception error) when (IsMediaError(error) || error is IOException or NotSupportedException)
        {
            return null;
        }
    }
}
