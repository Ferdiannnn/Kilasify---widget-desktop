using System;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;
using Microsoft.Win32;
using Sela.Lyrics;
using Sela.Media;
using Sela.Storage;
using Sela.UI;
using DrawingIcon = System.Drawing.Icon;
using Forms = System.Windows.Forms;
using PlacementMode = System.Windows.Controls.Primitives.PlacementMode;

namespace Sela;

public partial class MainWindow : Window
{
    private static readonly CultureInfo Indonesian = CultureInfo.GetCultureInfo("id-ID");
    private readonly SpotifyMediaSource _spotify = new();
    private readonly AutomaticLyrics _automaticLyrics = new(new LrclibClient());
    private readonly LocalData _data = new();
    private readonly WindowPlacement _placement;
    private readonly DispatcherTimer _displayTimer = new() { Interval = TimeSpan.FromMilliseconds(200) };
    private readonly DispatcherTimer _mediaTimer = new() { Interval = TimeSpan.FromSeconds(1) };
    private Forms.NotifyIcon? _tray;
    private Forms.ContextMenuStrip? _trayMenu;
    private DrawingIcon? _trayIcon;
    private Playback? _playback;
    private LrcLyrics? _localLyrics;
    private string? _lyricsError;
    private bool _automaticLyricsEnabled;
    private bool _mediaUnavailable;
    private bool _reading;
    private bool _controlling;
    private bool _placementQueued;
    private bool _dragging;
    private bool _closed;

    public MainWindow()
    {
        InitializeComponent();
        _placement = new WindowPlacement(this);
        _automaticLyricsEnabled = _data.LoadAutomaticLyrics();
        _automaticLyrics.Changed += UpdateDisplay;
        _displayTimer.Tick += (_, _) => UpdateDisplay();
        _mediaTimer.Tick += async (_, _) => await RefreshPlaybackAsync();
        IsVisibleChanged += (_, _) => RefreshLyricsLookup();
        UpdateDisplay();
    }

    private void Window_Loaded(object sender, RoutedEventArgs e)
    {
        if (_tray is not null)
            return;

        _placement.Restore(_data.LoadPosition());
        CreateTray();
        SizeChanged += (_, _) => KeepVisibleAfterLayout();
        SystemEvents.DisplaySettingsChanged += DisplaySettingsChanged;
        _displayTimer.Start();
        _mediaTimer.Start();
        _ = RefreshPlaybackAsync();
    }

    private void Window_Closed(object? sender, EventArgs e)
    {
        _closed = true;
        _automaticLyrics.Changed -= UpdateDisplay;
        _automaticLyrics.Update(null);
        _displayTimer.Stop();
        _mediaTimer.Stop();
        SystemEvents.DisplaySettingsChanged -= DisplaySettingsChanged;
        _tray?.Dispose();
        _trayMenu?.Dispose();
        _trayIcon?.Dispose();
    }

    private void CreateTray()
    {
        _trayMenu = new Forms.ContextMenuStrip();
        _trayMenu.Items.Add("Tampilkan Sela", null, (_, _) => ShowWidget());
        _trayMenu.Items.Add("Kembalikan ke tengah atas", null, (_, _) => ResetPosition());
        _trayMenu.Items.Add("Sembunyikan ke tray", null, (_, _) => Hide());
        _trayMenu.Items.Add(new Forms.ToolStripSeparator());
        _trayMenu.Items.Add("Keluar dari Sela", null, (_, _) => Close());
        var resource = Application.GetResourceStream(new Uri("/Sela;component/Assets/Sela.ico", UriKind.Relative));
        if (resource is not null)
        {
            using var stream = resource.Stream;
            using var icon = new DrawingIcon(stream);
            _trayIcon = (DrawingIcon)icon.Clone();
        }

        _tray = new Forms.NotifyIcon
        {
            Icon = _trayIcon ?? SystemIcons.Application,
            Text = "Sela",
            ContextMenuStrip = _trayMenu,
            Visible = true
        };
        _tray.MouseClick += (_, args) =>
        {
            if (args.Button == Forms.MouseButtons.Left)
                ShowWidget();
        };
    }

    private async Task RefreshPlaybackAsync()
    {
        if (_reading || _controlling || _closed)
            return;

        _reading = true;
        try
        {
            var playback = await _spotify.ReadAsync();
            if (!_closed)
                SetPlayback(playback, unavailable: false);
        }
        catch (Exception error) when (SpotifyMediaSource.IsMediaError(error))
        {
            Debug.WriteLine(error);
            if (!_closed)
                SetPlayback(null, unavailable: true);
        }
        finally
        {
            _reading = false;
        }
    }

    private void SetPlayback(Playback? playback, bool unavailable)
    {
        var trackChanged = _playback?.Track != playback?.Track;
        _playback = playback;
        _mediaUnavailable = unavailable;
        TrackText.Text = playback?.Track.Title ?? "Spotify";
        ArtistText.Text = unavailable ? "Media Windows belum tersedia" : playback?.Track.Artist switch
        {
            null => "Belum ada lagu",
            "" => "Spotify",
            var artist => artist
        };
        AlbumArt.ImageSource = playback?.Cover;
        AlbumPlaceholder.Visibility = playback?.Cover is null ? Visibility.Visible : Visibility.Collapsed;
        PlaybackPanel.Visibility = playback is null ? Visibility.Collapsed : Visibility.Visible;
        ImportButton.IsEnabled = playback is not null;

        var isPlaying = playback?.IsPlaying == true;
        PlayIconPath.Data = (Geometry)FindResource(isPlaying ? "PauseIcon" : "PlayIcon");
        SetButtonLabel(PlayButton, isPlaying ? "Jeda" : "Putar");
        UpdateMediaButtons();

        if (trackChanged)
            LoadLyrics(playback?.Track);

        RefreshLyricsLookup();
        UpdateDisplay();
    }

    private void LoadLyrics(Track? track)
    {
        _localLyrics = null;
        _lyricsError = null;
        if (track is null)
            return;

        try
        {
            _localLyrics = _data.LoadLyrics(track);
        }
        catch (Exception error) when (LocalData.IsFileError(error) || error is FormatException)
        {
            Debug.WriteLine(error);
            _lyricsError = "File lirik tersimpan gagal dibaca.";
        }
    }

    private void RefreshLyricsLookup()
    {
        var shouldLookUp = !_closed && IsVisible && _automaticLyricsEnabled && _localLyrics is null;
        _automaticLyrics.Update(shouldLookUp ? LyricsQuery.From(_playback) : null);
    }

    private void UpdateDisplay()
    {
        var now = DateTimeOffset.Now;
        ClockText.Text = now.ToString("HH':'mm", Indonesian);
        DateText.Text = now.ToString("ddd, d MMM yyyy", Indonesian);
        var position = _playback?.PositionAt(now);
        var timedLyrics = _localLyrics ?? _automaticLyrics.Result?.Timed;
        var (current, next) = timedLyrics is not null && position is { } currentPosition
            ? timedLyrics.At(currentPosition) : ("", "");
        var showPreview = Details.Visibility != Visibility.Visible && current.Length > 0;
        CompactLyricLine.Text = showPreview ? current.Split('\n', 2)[0] : "";
        CompactLyrics.Visibility = showPreview ? Visibility.Visible : Visibility.Collapsed;
        if (Details.Visibility != Visibility.Visible)
            return;

        var duration = _playback?.Duration;
        TimelinePanel.Visibility = duration.HasValue ? Visibility.Visible : Visibility.Hidden;
        if (duration is { } length)
        {
            var elapsed = position ?? TimeSpan.Zero;
            PositionText.Text = FormatTime(elapsed);
            DurationText.Text = FormatTime(length);
            PlaybackProgress.Value = Math.Clamp(elapsed.TotalSeconds / length.TotalSeconds, 0, 1);
        }

        var plain = timedLyrics?.Text ?? _automaticLyrics.Result?.Plain;
        var showSynced = timedLyrics is not null && position.HasValue;
        var showPlain = !showSynced && !string.IsNullOrEmpty(plain);
        LyricsHeading.Text = _automaticLyrics.Result is not null ? "Lirik · LRCLIB" : "Lirik";
        LyricsMessage.Visibility = showSynced || showPlain ? Visibility.Collapsed : Visibility.Visible;
        SyncedLyrics.Visibility = showSynced ? Visibility.Visible : Visibility.Collapsed;
        UnsyncedLyrics.Visibility = showPlain ? Visibility.Visible : Visibility.Collapsed;
        if (!showSynced && !showPlain)
            LyricsMessage.Text = LyricsStatusMessage();
        CurrentLine.Text = current;
        NextLine.Text = next;
        NextLine.Visibility = next.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        LyricsText.Text = showPlain ? plain : "";
        UnsyncedNote.Text = timedLyrics is null ? "Lirik ini tersedia tanpa penanda waktu." : "Menunggu posisi putar dari Spotify.";
    }

    private string LyricsStatusMessage()
    {
        if (_playback is null)
            return _mediaUnavailable ? "Sela sedang mencoba terhubung kembali ke media Windows." : "Putar lagu di aplikasi Spotify.";
        if (!_automaticLyricsEnabled)
            return _lyricsError ?? "Lirik otomatis dimatikan. Aktifkan kembali lewat menu widget atau impor file .lrc.";
        if (_automaticLyrics.Result?.Instrumental == true)
            return "Lagu ini tercatat sebagai instrumental.";

        return _automaticLyrics.Status switch
        {
            LyricsStatus.Searching => "Mencari lirik di LRCLIB…",
            LyricsStatus.Missing => "Lirik untuk versi lagu ini belum tersedia di LRCLIB.",
            LyricsStatus.Offline => "LRCLIB belum bisa dihubungi. Sela akan mencoba lagi.",
            LyricsStatus.Delayed => "Pencarian lirik akan dilanjutkan sebentar lagi.",
            _ => "Menunggu informasi lagu dari Spotify."
        };
    }

    private static string FormatTime(TimeSpan time) => $"{(int)time.TotalMinutes}:{time.Seconds:00}";

    private async Task SendControlAsync(PlaybackAction action)
    {
        if (_controlling)
            return;

        _controlling = true;
        UpdateMediaButtons();
        try
        {
            await _spotify.SendAsync(action);
        }
        finally
        {
            _controlling = false;
            UpdateMediaButtons();
        }

        await RefreshPlaybackAsync();
    }

    private void UpdateMediaButtons()
    {
        PreviousButton.IsEnabled = !_controlling && _playback?.CanPrevious == true;
        PlayButton.IsEnabled = !_controlling && _playback?.CanPlayPause == true;
        NextButton.IsEnabled = !_controlling && _playback?.CanNext == true;
    }

    private async void Previous_Click(object sender, RoutedEventArgs e) => await SendControlAsync(PlaybackAction.Previous);
    private async void Play_Click(object sender, RoutedEventArgs e) => await SendControlAsync(PlaybackAction.PlayPause);
    private async void Next_Click(object sender, RoutedEventArgs e) => await SendControlAsync(PlaybackAction.Next);

    private void Expand_Click(object sender, RoutedEventArgs e)
    {
        var expanded = Details.Visibility != Visibility.Visible;
        Details.Visibility = expanded ? Visibility.Visible : Visibility.Collapsed;
        ExpandIcon.Data = (Geometry)FindResource(expanded ? "ChevronUp" : "ChevronDown");
        SetButtonLabel(ExpandButton, expanded ? "Tutup panel musik dan lirik" : "Buka panel musik dan lirik");
        UpdateDisplay();
    }

    private static void SetButtonLabel(System.Windows.Controls.Button button, string label)
    {
        button.ToolTip = label;
        AutomationProperties.SetName(button, label);
    }

    private void Import_Click(object sender, RoutedEventArgs e)
    {
        if (_playback?.Track is not { } track)
            return;

        var dialog = new OpenFileDialog
        {
            Title = $"Pilih lirik untuk {track.Title}",
            Filter = "Lirik bertanda waktu (*.lrc)|*.lrc",
            CheckFileExists = true
        };
        if (dialog.ShowDialog(this) != true)
            return;

        try
        {
            var lyrics = _data.ImportLyrics(track, dialog.FileName);
            if (_playback?.Track == track)
            {
                _localLyrics = lyrics;
                _lyricsError = null;
                RefreshLyricsLookup();
                UpdateDisplay();
            }
        }
        catch (Exception error) when (LocalData.IsFileError(error) || error is FormatException)
        {
            Debug.WriteLine(error);
            var message = error is FormatException ? error.Message : "File lirik gagal dibaca atau disimpan.";
            MessageBox.Show(this, message, "Impor lirik", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
    }

    private void DragSurface_MouseLeftButtonDown(object sender, MouseButtonEventArgs e)
    {
        e.Handled = true;
        var before = _placement.ReadPosition();
        _dragging = true;
        try
        {
            DragMove();
        }
        finally
        {
            _dragging = false;
        }

        _placement.KeepVisible();
        var after = _placement.ReadPosition();
        if (before != after)
            SavePosition(after);
    }

    private void DisplaySettingsChanged(object? sender, EventArgs e) => Dispatcher.BeginInvoke(KeepVisibleAfterLayout);

    private void KeepVisibleAfterLayout()
    {
        if (_placementQueued || _dragging || _closed || !IsVisible)
            return;

        _placementQueued = true;
        Dispatcher.BeginInvoke(DispatcherPriority.Loaded, () =>
        {
            _placementQueued = false;
            if (IsVisible && !_dragging && !_closed)
                _placement.KeepVisible();
        });
    }

    private void SavePosition(WidgetPosition? position)
    {
        try
        {
            _data.SavePosition(position);
        }
        catch (Exception error) when (LocalData.IsFileError(error))
        {
            Debug.WriteLine(error);
            _tray?.ShowBalloonTip(3000, "Sela", "Posisi widget gagal disimpan.", Forms.ToolTipIcon.Warning);
        }
    }

    private void ShowWidget()
    {
        Show();
        _placement.KeepVisible();
    }

    private void ResetPosition()
    {
        Show();
        _placement.Restore(null);
        SavePosition(null);
    }

    private void Menu_Click(object sender, RoutedEventArgs e)
    {
        var menu = MenuButton.ContextMenu;
        AutoLyricsMenu.IsChecked = _automaticLyricsEnabled;
        menu.PlacementTarget = MenuButton;
        menu.Placement = PlacementMode.Bottom;
        menu.IsOpen = true;
    }

    private void AutoLyrics_Click(object sender, RoutedEventArgs e)
    {
        _automaticLyricsEnabled = AutoLyricsMenu.IsChecked;
        try
        {
            _data.SaveAutomaticLyrics(_automaticLyricsEnabled);
        }
        catch (Exception error) when (LocalData.IsFileError(error))
        {
            Debug.WriteLine(error);
            _tray?.ShowBalloonTip(3000, "Sela", "Pengaturan lirik gagal disimpan.", Forms.ToolTipIcon.Warning);
        }

        RefreshLyricsLookup();
        UpdateDisplay();
    }

    private void Reset_Click(object sender, RoutedEventArgs e) => ResetPosition();
    private void Hide_Click(object sender, RoutedEventArgs e) => Hide();
    private void Exit_Click(object sender, RoutedEventArgs e) => Close();
}
