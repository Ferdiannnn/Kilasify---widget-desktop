using System;
using System.Diagnostics;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Kilasify.Lyrics;
using Kilasify.Media;

namespace Kilasify.Storage;

internal sealed record WidgetPosition(int Left, int Top);

internal sealed class LocalData(string localAppData)
{
    public const int MaxLyricOffset = 5000;
    private const long MaxLyricsBytes = 1024 * 1024;
    private readonly string _directory = Path.Combine(localAppData, "Kilasify");
    private readonly string _legacyDirectory = Path.Combine(localAppData, "Sela");

    public LocalData() : this(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData)) { }

    private string PositionFile => Path.Combine(_directory, "position.json");
    private string AutomaticLyricsFile => Path.Combine(_directory, "automatic-lyrics.json");

    public void MigrateFromSela()
    {
        CopyLegacyFile("position.json");
        CopyLegacyFile("automatic-lyrics.json");

        var lyricsDirectory = Path.Combine(_legacyDirectory, "lyrics");
        if (!Directory.Exists(lyricsDirectory))
            return;

        try
        {
            foreach (var path in Directory.EnumerateFiles(lyricsDirectory, "*.lrc"))
                CopyLegacyFile(Path.Combine("lyrics", Path.GetFileName(path)));
        }
        catch (Exception error) when (IsFileError(error))
        {
            Debug.WriteLine(error);
        }
    }

    private void CopyLegacyFile(string relativePath)
    {
        var source = Path.Combine(_legacyDirectory, relativePath);
        var destination = Path.Combine(_directory, relativePath);
        if (!File.Exists(source) || File.Exists(destination))
            return;

        try
        {
            WriteAtomically(destination, temporary => File.Copy(source, temporary), overwrite: false);
        }
        catch (Exception error) when (IsFileError(error))
        {
            Debug.WriteLine(error);
        }
    }

    public WidgetPosition? LoadPosition()
    {
        try
        {
            return JsonSerializer.Deserialize<WidgetPosition>(File.ReadAllText(PositionFile));
        }
        catch (Exception error) when (IsFileError(error) || error is JsonException)
        {
            return null;
        }
    }

    public void SavePosition(WidgetPosition? position) => Write(PositionFile, JsonSerializer.Serialize(position));

    public bool LoadAutomaticLyrics()
    {
        try
        {
            return JsonSerializer.Deserialize<bool>(File.ReadAllText(AutomaticLyricsFile));
        }
        catch (Exception error) when (IsFileError(error) || error is JsonException)
        {
            return true;
        }
    }

    public void SaveAutomaticLyrics(bool enabled) => Write(AutomaticLyricsFile, JsonSerializer.Serialize(enabled));

    public int LoadLyricOffset(Track track)
    {
        try
        {
            var offset = JsonSerializer.Deserialize<int>(File.ReadAllText(LyricOffsetFile(track)));
            return Math.Clamp(offset, -MaxLyricOffset, MaxLyricOffset);
        }
        catch (Exception error) when (IsFileError(error) || error is JsonException)
        {
            return 0;
        }
    }

    public void SaveLyricOffset(Track track, int offset) => Write(LyricOffsetFile(track), JsonSerializer.Serialize(offset));

    public TimedLyrics? LoadLyrics(Track track)
    {
        var path = LyricsFile(track);
        return File.Exists(path) ? LrcLyrics.Parse(ReadLyrics(path)) : null;
    }

    public TimedLyrics ImportLyrics(Track track, string sourcePath)
    {
        var content = ReadLyrics(sourcePath);
        if (Encoding.UTF8.GetByteCount(content) > MaxLyricsBytes)
            throw new FormatException("Ukuran file lirik melebihi 1 MB saat disimpan sebagai UTF-8.");

        var lyrics = LrcLyrics.Parse(content);
        Write(LyricsFile(track), content);
        return lyrics;
    }

    public static bool IsFileError(Exception error) => error is IOException or UnauthorizedAccessException;

    private string LyricsFile(Track track) => Path.Combine(_directory, "lyrics", $"{TrackKey(track)}.lrc");

    private string LyricOffsetFile(Track track) => Path.Combine(_directory, "lyric-offsets", $"{TrackKey(track)}.json");

    private static string TrackKey(Track track) => Convert.ToHexString(SHA256.HashData(JsonSerializer.SerializeToUtf8Bytes(track)));

    private static string ReadLyrics(string path)
    {
        using var stream = File.OpenRead(path);
        if (stream.Length > MaxLyricsBytes)
            throw new FormatException("Ukuran file lirik melebihi 1 MB.");

        using var reader = new StreamReader(stream);
        return reader.ReadToEnd();
    }

    private static void Write(string path, string content) =>
        WriteAtomically(path, temporary => File.WriteAllText(temporary, content), overwrite: true);

    private static void WriteAtomically(string path, Action<string> stage, bool overwrite)
    {
        var parent = Path.GetDirectoryName(path)!;
        Directory.CreateDirectory(parent);
        var temporary = Path.Combine(parent, $"{Guid.NewGuid():N}.tmp");
        try
        {
            stage(temporary);
            File.Move(temporary, path, overwrite);
        }
        finally
        {
            if (File.Exists(temporary))
                File.Delete(temporary);
        }
    }
}
