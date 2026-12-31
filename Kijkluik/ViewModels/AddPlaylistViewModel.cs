using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Kijkluik.Core;

namespace Kijkluik.ViewModels;

public partial class AddPlaylistViewModel(AppState state, PlaylistImporter importer) : ObservableObject
{
    FileResult? _file;

    public string[] Sources { get; } = ["M3U via internetadres", "M3U-bestand op dit apparaat", "Xtream Codes"];

    [ObservableProperty, NotifyPropertyChangedFor(nameof(IsUrl)), NotifyPropertyChangedFor(nameof(IsFile)), NotifyPropertyChangedFor(nameof(IsXtream))]
    private int _sourceIndex;
    [ObservableProperty] private string _name = "";
    [ObservableProperty] private string _address = "";
    [ObservableProperty] private string _username = "";
    [ObservableProperty] private string _password = "";
    [ObservableProperty] private string _epgAddress = "";
    [ObservableProperty] private string _fileName = "Nog geen bestand gekozen";
    [ObservableProperty] private string? _error;
    [ObservableProperty] private bool _isBusy;

    public bool IsUrl => SourceIndex == 0;
    public bool IsFile => SourceIndex == 1;
    public bool IsXtream => SourceIndex == 2;

    [RelayCommand]
    async Task PickFileAsync()
    {
        // No type filter: Android has no reliable MIME type for .m3u.
        if (await FilePicker.Default.PickAsync() is not { } file) return;
        _file = file;
        FileName = file.FileName;
    }

    [RelayCommand]
    async Task SaveAsync()
    {
        Error = null;
        IsBusy = true;
        string? copy = null;
        try
        {
            var playlist = new Playlist
            {
                Kind = IsXtream ? PlaylistKind.Xtream : PlaylistKind.M3u,
                EpgUrl = EpgAddress.Trim() == "" ? null : PlaylistImporter.NormalizeUrl(EpgAddress),
            };
            if (IsFile)
            {
                if (_file == null) throw new FormatException("Kies eerst een bestand.");
                // Keep a copy: access to a picked file ends when the app closes.
                copy = Path.Combine(FileSystem.AppDataDirectory, $"{Guid.NewGuid():N}.m3u");
                await using var source = await _file.OpenReadAsync();
                await using var target = File.Create(copy);
                await source.CopyToAsync(target);
                playlist.Source = copy;
            }
            else playlist.Source = PlaylistImporter.NormalizeUrl(Address);
            if (IsXtream)
            {
                if (Username.Trim() == "" || Password == "") throw new FormatException("Vul je gebruikersnaam en wachtwoord in.");
                (playlist.Username, playlist.Password) = (Username.Trim(), Password);
            }
            playlist.Name = Name.Trim() != "" ? Name.Trim() : IsFile ? _file!.FileName : new Uri(playlist.Source).Host;

            await Task.Run(() => importer.ImportAsync(playlist));
            copy = null;
            state.Use(playlist);
            try
            {
                await Task.Run(() => importer.ImportEpgAsync(playlist));
                state.Changed();
            }
            catch (Exception ex)
            {
                await Shell.Current.DisplayAlert("Afspeellijst toegevoegd, gids niet", Errors.Describe(ex), "Oké");
            }
            await Shell.Current.GoToAsync("//live");
        }
        catch (Exception ex)
        {
            if (copy != null) File.Delete(copy);
            Error = Errors.Describe(ex);
        }
        finally { IsBusy = false; }
    }
}
