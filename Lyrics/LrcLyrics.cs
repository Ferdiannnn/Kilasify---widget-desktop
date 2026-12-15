using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Kilasify.Lyrics;

internal static partial class LrcLyrics
{
    public static TimedLyrics Parse(string content)
    {
        using var reader = new StringReader(content);
        var lines = new List<LyricLine>();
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
            var parsed = ReadLine(line[end..].Trim(), ReadTime(tags[0]));
            foreach (Match tag in tags)
                lines.Add(Shift(parsed, ReadTime(tag) - parsed.Start));
        }

        if (!lines.Any(line => line.Text.Length > 0))
            throw new FormatException("File tidak berisi lirik dengan penanda waktu LRC.");

        var timeShift = TimeSpan.FromMilliseconds(-(long)offset);
        return new TimedLyrics(lines.Select(line => Shift(line, timeShift)));
    }

    private static LyricLine ReadLine(string text, TimeSpan start)
    {
        var tags = WordTag().Matches(text);
        if (tags.Count == 0)
            return new LyricLine(start, text);

        var words = new List<LyricWord>();
        if (tags[0].Index > 0)
            words.Add(new LyricWord(text[..tags[0].Index], start, ReadTime(tags[0])));

        for (var i = 0; i < tags.Count; i++)
        {
            var from = tags[i].Index + tags[i].Length;
            var to = i + 1 < tags.Count ? tags[i + 1].Index : text.Length;
            if (to > from)
            {
                TimeSpan? end = i + 1 < tags.Count ? ReadTime(tags[i + 1]) : null;
                words.Add(new LyricWord(text[from..to], ReadTime(tags[i]), end));
            }
        }

        var lineText = string.Concat(words.Select(word => word.Text)).Trim();
        TimeSpan? lineEnd = tags[^1].Index + tags[^1].Length == text.Length ? ReadTime(tags[^1]) : null;
        return new LyricLine(start, lineText, lineEnd > start ? lineEnd : null, words);
    }

    private static LyricLine Shift(LyricLine line, TimeSpan shift) => shift == TimeSpan.Zero ? line : line with
    {
        Start = line.Start + shift,
        End = line.End + shift,
        Words = line.Words?.Select(word => word with { Start = word.Start + shift, End = word.End + shift }).ToArray()
    };

    private static TimeSpan ReadTime(Match tag)
    {
        var minutes = int.Parse(tag.Groups[1].Value, CultureInfo.InvariantCulture);
        var seconds = int.Parse(tag.Groups[2].Value, CultureInfo.InvariantCulture);
        var fraction = int.Parse(tag.Groups[3].Value.PadRight(3, '0'), CultureInfo.InvariantCulture);
        return TimeSpan.FromMilliseconds(minutes * 60_000L + seconds * 1000 + fraction);
    }

    [GeneratedRegex(@"\G\s*\[([0-9]{1,5}):([0-5][0-9])(?:[.:]([0-9]{1,3}))?\]")]
    private static partial Regex TimeTag();

    [GeneratedRegex(@"^\[offset:\s*([+-]?[0-9]+)\s*\]$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
    private static partial Regex OffsetTag();

    [GeneratedRegex(@"<([0-9]{1,5}):([0-5][0-9])(?:[.:]([0-9]{1,3}))?>")]
    private static partial Regex WordTag();
}
