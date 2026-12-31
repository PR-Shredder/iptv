using Kijkluik.ViewModels;

namespace Kijkluik.Views;

public partial class SettingsPage : ContentPage
{
    readonly SettingsViewModel _vm;

    public SettingsPage(SettingsViewModel vm)
    {
        InitializeComponent();
        BindingContext = _vm = vm;
    }

    protected override async void OnAppearing()
    {
        base.OnAppearing();
        await _vm.LoadAsync();
    }
}
