using System;

namespace Kilasify.Media;

internal sealed class PlaybackClock
{
    private Playback? _lastSample;
    private Playback? _lastPlayback;

    public Playback Update(Playback sample, DateTimeOffset now)
    {
        var previous = _lastSample;
        var sameTrack = previous?.Track == sample.Track;
        var sameTimestamp = sameTrack && previous!.UpdatedAt == sample.UpdatedAt;
        var playback = sample;

        if (sameTimestamp && previous!.Position == sample.Position && _lastPlayback is { } last)
        {
            // Playback status can change before the player publishes a new position.
            var rateChanged = sample.IsPlaying != last.IsPlaying || sample.Rate != last.Rate;
            playback = sample with
            {
                Position = rateChanged ? last.PositionAt(now) : last.Position,
                UpdatedAt = rateChanged ? now : last.UpdatedAt
            };
        }
        else if (sameTimestamp || sample.UpdatedAt < DateTimeOffset.UnixEpoch || sample.UpdatedAt > now)
        {
            playback = sample with { UpdatedAt = now };
        }

        _lastSample = sample;
        _lastPlayback = playback;
        return playback;
    }

    public void Reset()
    {
        _lastSample = null;
        _lastPlayback = null;
    }
}
