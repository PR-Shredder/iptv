using Kijkluik.ViewModels;

namespace Kijkluik.Views;

public partial class GuidePage : ContentPage
{
    readonly GuideViewModel _vm;

    public GuidePage(GuideViewModel vm)
    {
        InitializeComponent();
        BindingContext = _vm = vm;
    }

    protected override async void OnAppearing()
    {
        base.OnAppearing();
        await _vm.AppearAsync();
    }
}
