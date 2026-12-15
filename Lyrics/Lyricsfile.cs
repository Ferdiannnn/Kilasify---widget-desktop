using System;
using System.Collections.Generic;
using System.Linq;
using YamlDotNet.Core;
using YamlDotNet.Serialization;
using YamlDotNet.Serialization.NamingConventions;

namespace Kilasify.Lyrics;

internal static class Lyricsfile
{
    private static readonly IDeserializer Reader = new DeserializerBuilder()
        .WithNamingConvention(UnderscoredNamingConvention.Instance)
        .IgnoreUnmatchedProperties()
        .WithDuplicateKeyChecking()
        .WithMaximumRecursion(16)
        .Build();

    public static TimedLyrics? Read(string yaml)
    {
        Document? document;
        try
        {
            document = Reader.Deserialize<Document>(yaml);
        }
        catch (YamlException)
        {
            return null;
        }

        if (document is not { Version: "1.0", Lines: { Count: > 0 } entries })
            return null;

        var lines = new List<LyricLine>();
        foreach (var entry in entries)
        {
            if (entry?.StartMs is not (>= 0) || entry.Text is null)
                continue;

            var start = TimeSpan.FromMilliseconds(entry.StartMs.Value);
            var end = ReadEnd(entry);
            lines.Add(new LyricLine(start, entry.Text, end, ReadWords(entry)));
        }

        return lines.Any(line => line.Text.Length > 0) ? new TimedLyrics(lines) : null;
    }

    private static IReadOnlyList<LyricWord>? ReadWords(Entry line)
    {
        if (line.Words is not { Count: > 0 } entries)
            return null;

        var words = new List<LyricWord>(entries.Count);
        foreach (var entry in entries)
        {
            if (entry?.StartMs is not (>= 0) || entry.Text is null)
                return null;

            words.Add(new LyricWord(entry.Text, TimeSpan.FromMilliseconds(entry.StartMs.Value), ReadEnd(entry)));
        }

        return string.Concat(words.Select(word => word.Text)) == line.Text ? words : null;
    }

    private static TimeSpan? ReadEnd(Entry entry) => entry.EndMs is { } end && end >= entry.StartMs
        ? TimeSpan.FromMilliseconds(end) : null;

    private sealed class Document
    {
        public string? Version { get; set; }
        public List<Entry?>? Lines { get; set; }
    }

    private sealed class Entry
    {
        public string? Text { get; set; }
        public int? StartMs { get; set; }
        public int? EndMs { get; set; }
        public List<Entry?>? Words { get; set; }
    }
}
