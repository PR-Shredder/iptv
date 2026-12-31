using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Kijkluik.Core;

namespace Kijkluik.ViewModels;

public record PlaylistItem(Playlist Playlist, bool IsActive)
{
    public string Info => $"{(Playlist.Kind == PlaylistKind.Xtream ? "Xtream Codes" : "M3U")}, vernieuwd op {Playlist.RefreshedUtc?.ToLocalTime():dd-MM-yyyy HH:mm}";
}

public record ProfileItem(Profile Profile, bool IsActive);

public partial class SettingsViewModel(AppState state, PlaylistRepository playlists, ProfileRepository profiles, PlaylistImporter importer) : ObservableObject
{
    [ObservableProperty] private List<PlaylistItem> _playlistItems = [];
    [ObservableProperty] private List<ProfileItem> _profileItems = [];
    [ObservableProperty] private string _newProfileName = "";
    [ObservableProperty, NotifyPropertyChangedFor(nameof(IsBusy))] private string? _busyText;

    public bool IsBusy => BusyText != null;

    public async Task LoadAsync()
    {
        await state.EnsureLoadedAsync();
        PlaylistItems = (await playlists.GetAllAsync()).ConvertAll(p => new PlaylistItem(p, p.Id == state.Playlist?.Id));
        ProfileItems = (await profiles.GetAllAsync()).ConvertAll(p => new ProfileItem(p, p.Id == state.Profile.Id));
    }

    [RelayCommand]
    Task AddPlaylistAsync() => Shell.Current.GoToAsync("toevoegen");

    [RelayCommand]
    async Task UsePlaylistAsync(PlaylistItem item)
    {
        state.Use(item.Playlist);
        await LoadAsync();
    }

    [RelayCommand]
    async Task RefreshPlaylistAsync(PlaylistItem item)
    {
        if (IsBusy) return;
        BusyText = $"{item.Playlist.Name} vernieuwen…";
        try
        {
            var count = await Task.Run(() => importer.ImportAsync(item.Playlist));
            var programs = await Task.Run(() => importer.ImportEpgAsync(item.Playlist));
            await Shell.Current.DisplayAlert("Vernieuwd", $"{count} titels en {programs} programma's in de gids.", "Oké");
        }
        catch (Exception ex)
        {
            await Shell.Current.DisplayAlert("Vernieuwen mislukt", Errors.Describe(ex), "Oké");
        }
        finally { BusyText = null; }
        if (item.IsActive) state.Use(item.Playlist);
        await LoadAsync();
    }

    [RelayCommand]
    async Task DeletePlaylistAsync(PlaylistItem item)
    {
        if (IsBusy || !await Shell.Current.DisplayAlert("Afspeellijst verwijderen?",
                $"{item.Playlist.Name} verdwijnt, met de favorieten en kijkvoortgang van alle profielen.", "Verwijderen", "Annuleren"))
            return;
        await playlists.DeleteAsync(item.Playlist);
        if (item.Playlist.Source.StartsWith(FileSystem.AppDataDirectory)) File.Delete(item.Playlist.Source);
        if (item.IsActive) state.Use((await playlists.GetAllAsync()).FirstOrDefault());
        await LoadAsync();
    }

    [RelayCommand]
    async Task UseProfileAsync(ProfileItem item)
    {
        state.Use(item.Profile);
        await LoadAsync();
    }

    [RelayCommand]
    async Task AddProfileAsync()
    {
        if (NewProfileName.Trim() == "") return;
        await profiles.AddAsync(new Profile { Name = NewProfileName.Trim() });
        NewProfileName = "";
        await LoadAsync();
    }

    [RelayCommand]
    async Task DeleteProfileAsync(ProfileItem item)
    {
        if (ProfileItems.Count == 1)
        {
            await Shell.Current.DisplayAlert("Kan niet verwijderen", "Er moet minstens één profiel zijn.", "Oké");
            return;
        }
        if (!await Shell.Current.DisplayAlert("Profiel verwijderen?",
                $"De favorieten en kijkvoortgang van {item.Profile.Name} verdwijnen.", "Verwijderen", "Annuleren")) return;
        await profiles.DeleteAsync(item.Profile);
        if (item.IsActive) state.Use((await profiles.GetAllAsync())[0]);
        await LoadAsync();
    }
}
