using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;
using Kilasify.Lyrics;

namespace Kilasify.UI;

public sealed partial class KaraokeText : TextBlock
{
    private static readonly Color Waiting = Color.FromRgb(162, 180, 170);
    private static readonly Color Active = Color.FromRgb(195, 255, 225);
    private static readonly Brush WaitingBrush = FrozenBrush(Waiting);
    private static readonly Brush SungBrush = FrozenBrush(Color.FromRgb(126, 232, 174));
    private readonly List<Part> _parts = new();
    private LyricCue? _cue;
    private TimeSpan? _nextStart;
    private TimeSpan? _trackEnd;

    internal void Show(LyricCue? cue, TimeSpan? nextStart, TimeSpan? trackEnd, TimeSpan position)
    {
        if (!ReferenceEquals(cue, _cue) || nextStart != _nextStart || trackEnd != _trackEnd)
        {
            _cue = cue;
            _nextStart = nextStart;
            _trackEnd = trackEnd;
            Rebuild();
        }

        foreach (var part in _parts)
            part.SetPosition(position);
    }

    private void Rebuild()
    {
        Inlines.Clear();
        _parts.Clear();
        var compact = TextWrapping == TextWrapping.NoWrap;
        var label = compact ? _cue?.Lines.FirstOrDefault()?.Text : _cue?.Text;
        AutomationProperties.SetName(this, label ?? "");
        if (_cue is null)
            return;

        var lines = compact ? _cue.Lines.Take(1) : _cue.Lines;
        foreach (var line in lines)
        {
            if (Inlines.Count > 0)
                Inlines.Add(new LineBreak());

            var end = GetEnd(line);
            if (line.Words is { Count: > 0 } words)
                AddTimedWords(words, end);
            else
                AddEstimatedWords(line, end);
        }
    }

    private TimeSpan GetEnd(LyricLine line)
    {
        if (line.End is { } end)
            return end;

        var estimated = line.Start + TimeSpan.FromSeconds(_nextStart.HasValue ? 8 : 4);
        if (_nextStart is { } next && next < estimated)
            estimated = next;
        if (_trackEnd is { } trackEnd && trackEnd < estimated)
            estimated = trackEnd;
        return estimated >= line.Start ? estimated : line.Start;
    }

    private void AddTimedWords(IReadOnlyList<LyricWord> words, TimeSpan lineEnd)
    {
        for (var i = 0; i < words.Count; i++)
        {
            var word = words[i];
            var end = word.End ?? (i + 1 < words.Count ? words[i + 1].Start : lineEnd);
            AddPart(word.Text, word.Start, end >= word.Start ? end : word.Start);
        }
    }

    private void AddEstimatedWords(LyricLine line, TimeSpan end)
    {
        var words = Word().Matches(line.Text);
        var weights = words.Select(word => Math.Max(1, word.Value.AsSpan().Trim().Length)).ToArray();
        var total = weights.Sum();
        var interval = end - line.Start;
        var elapsed = 0;
        for (var i = 0; i < words.Count; i++)
        {
            var start = line.Start + interval * ((double)elapsed / total);
            elapsed += weights[i];
            var wordEnd = line.Start + interval * ((double)elapsed / total);
            AddPart(words[i].Value, start, wordEnd);
        }
    }

    private void AddPart(string text, TimeSpan start, TimeSpan end)
    {
        var run = new Run(text) { Foreground = WaitingBrush };
        Inlines.Add(run);
        _parts.Add(new Part(run, start, end));
    }

    private static Brush FrozenBrush(Color color)
    {
        var brush = new SolidColorBrush(color);
        brush.Freeze();
        return brush;
    }

    private sealed class Part(Run run, TimeSpan start, TimeSpan end)
    {
        private LinearGradientBrush? _gradient;
        private double _lastProgress;

        public void SetPosition(TimeSpan position)
        {
            var progress = position < start ? 0 : position >= end ? 1 : (position - start) / (end - start);
            if (progress == _lastProgress)
                return;

            _lastProgress = progress;
            if (progress <= 0)
                run.Foreground = WaitingBrush;
            else if (progress >= 1)
                run.Foreground = SungBrush;
            else
            {
                _gradient ??= new LinearGradientBrush(Active, Waiting, new Point(0, 0.5), new Point(1, 0.5));
                _gradient.GradientStops[0].Offset = Math.Max(0, progress - 0.08);
                _gradient.GradientStops[1].Offset = Math.Min(1, progress + 0.04);
                run.Foreground = _gradient;
            }
        }
    }

    [GeneratedRegex(@"\S+\s*|\s+")]
    private static partial Regex Word();
}
