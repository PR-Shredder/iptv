using Kijkluik.Core;
using Kijkluik.ViewModels;

namespace Kijkluik.Views;

public partial class LibraryPage : ContentPage
{
    readonly LibraryViewModel _vm;

    public LibraryPage(LibraryViewModel vm, MediaKind kind)
    {
        InitializeComponent();
        BindingContext = _vm = vm;
        vm.Kind = kind;
        (Title, Search.Placeholder) = kind switch
        {
            MediaKind.Live => ("Live", "Zoek een zender"),
            MediaKind.Movie => ("Films", "Zoek een film"),
            _ => ("Series", "Zoek een serie"),
        };
        if (kind == MediaKind.Live)
        {
            List.ItemTemplate = (DataTemplate)Resources["ChannelRow"];
            return;
        }
        var grid = new GridItemsLayout(2, ItemsLayoutOrientation.Vertical);
        List.ItemsLayout = grid;
        List.ItemTemplate = (DataTemplate)Resources["PosterCell"];
        SizeChanged += (_, _) => grid.Span = Math.Max(2, (int)(Width / 170));
    }

    protected override async void OnAppearing()
    {
        base.OnAppearing();
        await _vm.AppearAsync();
    }

    void OnSelected(object? sender, SelectionChangedEventArgs e)
    {
        if (List.SelectedItem is not ChannelItem item) return;
        List.SelectedItem = null;
        _vm.OpenCommand.Execute(item);
    }
}
