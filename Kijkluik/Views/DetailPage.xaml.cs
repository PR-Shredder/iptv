using Kijkluik.Core;
using Kijkluik.ViewModels;

namespace Kijkluik.Views;

public partial class DetailPage : ContentPage
{
    readonly DetailViewModel _vm;

    public DetailPage(DetailViewModel vm)
    {
        InitializeComponent();
        BindingContext = _vm = vm;
    }

    protected override async void OnAppearing()
    {
        base.OnAppearing();
        await _vm.UpdateResumeAsync();
    }

    void OnSelected(object? sender, SelectionChangedEventArgs e)
    {
        if (EpisodeList.SelectedItem is not Channel episode) return;
        EpisodeList.SelectedItem = null;
        _vm.PlayEpisodeCommand.Execute(episode);
    }
}
