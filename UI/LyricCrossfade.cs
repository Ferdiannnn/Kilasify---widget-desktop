using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media.Animation;

namespace Kilasify.UI;

internal sealed class LyricCrossfade(TextBlock incoming, TextBlock outgoing)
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
            if (!animate && (incoming.HasAnimatedProperties || _fadeOut is not null))
                Stop();
            return;
        }

        var previousText = _text.Length > 0 ? _text : outgoing.Text;
        var previousOpacity = _text.Length > 0 ? incoming.Opacity : outgoing.Opacity;
        Stop();
        _text = text;
        if (!animate)
            return;

        if (previousText.Length > 0 && previousText != text && previousOpacity > 0)
        {
            outgoing.Text = previousText;
            outgoing.Visibility = Visibility.Visible;

            var fade = new DoubleAnimation(previousOpacity, 0, FadeDuration);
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

        if (text.Length > 0)
            incoming.BeginAnimation(UIElement.OpacityProperty, new DoubleAnimation(0.25, 1, FadeDuration)
            {
                FillBehavior = FillBehavior.Stop
            });
    }

    private void Stop()
    {
        incoming.BeginAnimation(UIElement.OpacityProperty, null);
        ClearOutgoing();
    }

    private void ClearOutgoing()
    {
        _fadeOut = null;
        outgoing.BeginAnimation(UIElement.OpacityProperty, null);
        outgoing.Visibility = Visibility.Collapsed;
        outgoing.Text = "";
    }
}
