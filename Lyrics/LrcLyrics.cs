using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Sela.Lyrics;

internal sealed partial class LrcLyrics
{
    private readonly Line[] _lines;

    private LrcLyrics(Line[] lines)
    {
        _lines = lines;
        Text = string.Join("\n", lines.Select(line => line.Text));
    }

    public string Text { get; }

    public (string Current, string Next) At(TimeSpan position)
    {
        var low = 0;
        var high = _lines.Length;
        while (low < high)
        {
            var middle = low + (high - low) / 2;
            if (_lines[middle].Time <= position)
                low = middle + 1;
            else
                high = middle;
        }

        var current = low == 0 ? "" : _lines[low - 1].Text;
        var next = low == _lines.Length ? "" : _lines[low].Text;
        return (current, next);
    }

    public static LrcLyrics Parse(string content)
    {
        using var reader = new StringReader(content);
        var lines = new List<Line>();
        var offset = 0;
        while (reader.ReadLine() is { } line)
        {
            line = line.Trim();
            var offsetTag = OffsetTag().Match(line);
            if (offsetTag.Success && int.TryParse(offsetTag.Groups[1].Value, NumberStyles.AllowLeadingSign,
                    CultureInfo.InvariantCulture, out var parsedOffset))
            {
                offset = parsedOffset;
                continue;
            }

            var tags = TimeTag().Matches(line);
            if (tags.Count == 0)
                continue;

            var end = tags[^1].Index + tags[^1].Length;
            var text = WordTag().Replace(line[end..], "").Trim();
            foreach (Match tag in tags)
            {
                var minutes = int.Parse(tag.Groups[1].Value, CultureInfo.InvariantCulture);
                var seconds = int.Parse(tag.Groups[2].Value, CultureInfo.InvariantCulture);
                var fraction = tag.Groups[3].Value.PadRight(3, '0');
                var milliseconds = int.Parse(fraction, CultureInfo.InvariantCulture);
                lines.Add(new Line(TimeSpan.FromMilliseconds(minutes * 60_000L + seconds * 1000 + milliseconds), text));
            }
        }

        if (!lines.Any(line => line.Text.Length > 0))
            throw new FormatException("File tidak berisi lirik dengan penanda waktu LRC.");

        var offsetTime = TimeSpan.FromMilliseconds(offset);
        return new LrcLyrics(lines.GroupBy(line => line.Time)
            .OrderBy(group => group.Key)
            .Select(group => new Line(group.Key - offsetTime,
                string.Join("\n", group.Select(line => line.Text).Where(text => text.Length > 0).Distinct())))
            .ToArray());
    }

    private sealed record Line(TimeSpan Time, string Text);

    [GeneratedRegex(@"\G\s*\[([0-9]{1,5}):([0-5][0-9])(?:[.:]([0-9]{1,3}))?\]")]
    private static partial Regex TimeTag();

    [GeneratedRegex(@"^\[offset:\s*([+-]?[0-9]+)\s*\]$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
    private static partial Regex OffsetTag();

    [GeneratedRegex(@"<[0-9]{1,5}:[0-5][0-9](?:[.:][0-9]{1,3})?>")]
    private static partial Regex WordTag();
}
