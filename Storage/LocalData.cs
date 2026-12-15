using System;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Sela.Lyrics;
using Sela.Media;

namespace Sela.Storage;

internal sealed record WidgetPosition(int Left, int Top);

internal sealed class LocalData
{
    private const long MaxLyricsBytes = 1024 * 1024;
    private readonly string _directory = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Sela");

    private string PositionFile => Path.Combine(_directory, "position.json");
    private string AutomaticLyricsFile => Path.Combine(_directory, "automatic-lyrics.json");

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

    private string LyricsFile(Track track)
    {
        var key = Convert.ToHexString(SHA256.HashData(JsonSerializer.SerializeToUtf8Bytes(track)));
        return Path.Combine(_directory, "lyrics", $"{key}.lrc");
    }

    private static string ReadLyrics(string path)
    {
        using var stream = File.OpenRead(path);
        if (stream.Length > MaxLyricsBytes)
            throw new FormatException("Ukuran file lirik melebihi 1 MB.");

        using var reader = new StreamReader(stream);
        return reader.ReadToEnd();
    }

    private static void Write(string path, string content)
    {
        var parent = Path.GetDirectoryName(path)!;
        Directory.CreateDirectory(parent);
        var temporary = Path.Combine(parent, $"{Guid.NewGuid():N}.tmp");
        try
        {
            File.WriteAllText(temporary, content);
            File.Move(temporary, path, overwrite: true);
        }
        finally
        {
            if (File.Exists(temporary))
                File.Delete(temporary);
        }
    }
}
