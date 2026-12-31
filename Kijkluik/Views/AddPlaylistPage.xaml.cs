using Kijkluik.ViewModels;

namespace Kijkluik.Views;

public partial class AddPlaylistPage : ContentPage
{
    public AddPlaylistPage(AddPlaylistViewModel vm)
    {
        InitializeComponent();
        BindingContext = vm;
    }
}
