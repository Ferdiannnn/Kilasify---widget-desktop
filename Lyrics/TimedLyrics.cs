using System;
using System.Collections.Generic;
using System.Linq;

namespace Kilasify.Lyrics;

internal sealed record LyricWord(string Text, TimeSpan Start, TimeSpan? End = null);

internal sealed record LyricLine(TimeSpan Start, string Text, TimeSpan? End = null, IReadOnlyList<LyricWord>? Words = null);

internal sealed class LyricCue(LyricLine[] lines, TimeSpan start)
{
    public IReadOnlyList<LyricLine> Lines { get; } = lines;
    public TimeSpan Start { get; } = start;
    public TimeSpan? End { get; } = lines.Length > 0 && lines.All(line => line.End.HasValue)
        ? lines.Max(line => line.End) : null;
    public string Text { get; } = string.Join("\n", lines.Select(line => line.Text));
}

internal readonly record struct LyricFrame(LyricCue? Current, LyricCue? Next);

internal sealed class TimedLyrics
{
    private readonly LyricCue[] _cues;

    public TimedLyrics(IEnumerable<LyricLine> lines)
    {
        _cues = lines.GroupBy(line => line.Start).OrderBy(group => group.Key)
            .Select(group => new LyricCue(group.Where(line => line.Text.Length > 0)
                .DistinctBy(line => line.Text).ToArray(), group.Key))
            .ToArray();
        Text = string.Join("\n", _cues.Select(cue => cue.Text));
    }

    public string Text { get; }

    public LyricFrame At(TimeSpan position)
    {
        var low = 0;
        var high = _cues.Length;
        while (low < high)
        {
            var middle = low + (high - low) / 2;
            if (_cues[middle].Start <= position)
                low = middle + 1;
            else
                high = middle;
        }

        var current = low == 0 ? null : _cues[low - 1];
        if (current?.End is { } end && position >= end)
            current = null;
        return new LyricFrame(current, low == _cues.Length ? null : _cues[low]);
    }
}
