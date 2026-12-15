using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media.Animation;

namespace Kilasify.UI;

internal sealed class LyricCrossfade(TextBlock outgoing)
{
    private static readonly Duration FadeDuration = new(TimeSpan.FromMilliseconds(160));
    private DoubleAnimation? _fadeOut;
    private string _text = "";

    public bool HasText => _text.Length > 0 || _fadeOut is not null;
    public event Action? FadeOutFinished;

    public void Show(string text, bool animate)
    {
        if (text == _text)
        {
            if (!animate && _fadeOut is not null)
                ClearOutgoing();
            return;
        }

        var previousText = _text.Length > 0 ? _text : outgoing.Text;
        var previousOpacity = _text.Length > 0 ? 1 : outgoing.Opacity;
        ClearOutgoing();
        _text = text;
        if (!animate)
            return;

        if (previousText.Length > 0 && previousText != text && previousOpacity > 0)
        {
            outgoing.Text = previousText;
            outgoing.Visibility = Visibility.Visible;

            var opacity = text.Length == 0 ? previousOpacity : Math.Min(previousOpacity, 0.35);
            var fade = new DoubleAnimation(opacity, 0, FadeDuration);
            _fadeOut = fade;
            fade.Completed += (_, _) =>
            {
                if (_fadeOut != fade)
                    return;

                ClearOutgoing();
                FadeOutFinished?.Invoke();
            };
            outgoing.BeginAnimation(UIElement.OpacityProperty, fade);
        }
    }

    private void ClearOutgoing()
    {
        _fadeOut = null;
        outgoing.BeginAnimation(UIElement.OpacityProperty, null);
        outgoing.Visibility = Visibility.Collapsed;
        outgoing.Text = "";
    }
}
