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

internal readonly record struct LyricFrame(LyricCue? Current, LyricCue? Next, TimeSpan? CurrentBoundary);

internal sealed class TimedLyrics
{
    private static readonly TimeSpan ShortGap = TimeSpan.FromMilliseconds(200);
    private readonly LyricCue[] _cues;
    private readonly LyricCue[] _textCues;

    public TimedLyrics(IEnumerable<LyricLine> lines)
    {
        _cues = lines.GroupBy(line => line.Start).OrderBy(group => group.Key)
            .Select(group => new LyricCue(group.Where(line => line.Text.Length > 0)
                .DistinctBy(line => line.Text).ToArray(), group.Key))
            .ToArray();
        _textCues = _cues.Where(cue => cue.Lines.Count > 0).ToArray();
        Text = string.Join("\n", _cues.Select(cue => cue.Text));
    }

    public string Text { get; }

    public LyricFrame At(TimeSpan position)
    {
        var nextIndex = FindAfter(_cues, position);
        var textIndex = FindAfter(_textCues, position);
        var next = textIndex < _textCues.Length ? _textCues[textIndex] : null;
        var boundary = nextIndex < _cues.Length ? _cues[nextIndex].Start : (TimeSpan?)null;
        var current = nextIndex > 0 ? _cues[nextIndex - 1] : null;
        if (current is { Lines.Count: > 0 } && (current.End is not { } end || position < end))
            return new LyricFrame(current, next, boundary);

        if (next is not null && textIndex > 0 && next.Start - position <= ShortGap)
        {
            var previous = _textCues[textIndex - 1];
            var marker = _cues[FindAfter(_cues, previous.Start)].Start;
            var previousEnd = previous.End is { } explicitEnd && explicitEnd < marker ? explicitEnd : marker;
            if (next.Start - previousEnd <= ShortGap)
                return new LyricFrame(previous, next, marker);
        }

        return new LyricFrame(null, next, null);
    }

    private static int FindAfter(LyricCue[] cues, TimeSpan position)
    {
        var low = 0;
        var high = cues.Length;
        while (low < high)
        {
            var middle = low + (high - low) / 2;
            if (cues[middle].Start <= position)
                low = middle + 1;
            else
                high = middle;
        }

        return low;
    }
}
