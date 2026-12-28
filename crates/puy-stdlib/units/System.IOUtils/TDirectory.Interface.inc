type
  /// Whether the listings of `TDirectory` go into the subdirectories.
  TSearchOption = (soTopDirectoryOnly, soAllDirectories);

  // docs/spec/stdlib/System.IOUtils/TDirectory.md
  /// Creates, deletes and lists directories.
  ///
  /// The listings give each path as `Path` joined with the name, sorted by name in the order of the
  /// code points on every target; with `soAllDirectories`, the entries of a directory come before
  /// those of its subdirectories. Links to directories are listed but not entered. In a search
  /// pattern `*` is any run of characters and `?` is one, but `*.*` is every name, also one without
  /// a `.`; only Windows ignores the case.
  ///
  /// A missing directory raises `EDirectoryNotFoundException`, an empty path `EArgumentException`,
  /// and any other failure `EInOutError` with the reason in `ErrorKind`. For the times of a
  /// directory use the methods of `TFile`.
  TDirectory = record
  public
    /// Whether there is a directory. Without `FollowLink`, a symbolic link to one does not count.
    class function Exists(const Path: string; FollowLink: Boolean = True): Boolean; static;
    /// Creates the directory with its missing parents. Does nothing when it exists already.
    class procedure CreateDirectory(const Path: string); static;
    /// Creates one directory with exactly `Permissions`, whatever the umask, as `TFile.CreateNew`
    /// does a file (Puy only). Anything already at `Path`, a directory too, raises `EInOutError`
    /// with `ekAlreadyExists`; a missing parent raises `EDirectoryNotFoundException`.
    class procedure CreateNew(const Path: string; const Permissions: TFilePermissions); static;
    /// Deletes an empty directory. Raises `EInOutError` for one that is not empty.
    class procedure Delete(const Path: string); overload; static;
    /// With `Recursive`, deletes everything in the directory first. Symbolic links in it are
    /// deleted, not followed.
    class procedure Delete(const Path: string; const Recursive: Boolean); overload; static;
    /// Renames or moves a directory, within one file system. Raises `EInOutError` when
    /// `DestDirName` exists.
    class procedure Move(const SourceDirName, DestDirName: string); static;
    /// Copies a directory with everything in it, creating `DestDirName` and its missing parents.
    /// Files that are there already are replaced. A link to a file is copied as the file; a link to
    /// a directory raises `EInOutError`. Raises `EArgumentException` for a copy into itself.
    class procedure Copy(const SourceDirName, DestDirName: string); static;
    /// Whether the directory has no entry.
    class function IsEmpty(const Path: string): Boolean; static;
    /// The paths of everything in the directory that is not a directory, sorted by name.
    class function GetFiles(const Path: string): TArray<string>; overload; static;
    class function GetFiles(
      const Path: string;
      const SearchOption: TSearchOption
    ): TArray<string>; overload; static;
    class function GetFiles(const Path, SearchPattern: string): TArray<string>; overload; static;
    class function GetFiles(
      const Path, SearchPattern: string;
      const SearchOption: TSearchOption
    ): TArray<string>; overload; static;
    /// The paths of the directories in the directory, sorted by name.
    class function GetDirectories(const Path: string): TArray<string>; overload; static;
    class function GetDirectories(
      const Path: string;
      const SearchOption: TSearchOption
    ): TArray<string>; overload; static;
    class function GetDirectories(const Path, SearchPattern: string): TArray<string>; overload;
        static;
    class function GetDirectories(
      const Path, SearchPattern: string;
      const SearchOption: TSearchOption
    ): TArray<string>; overload; static;
    /// The paths of the files and the directories in the directory, sorted by name.
    class function GetFileSystemEntries(const Path: string): TArray<string>; overload; static;
    class function GetFileSystemEntries(
      const Path: string;
      const SearchOption: TSearchOption
    ): TArray<string>; overload; static;
    class function GetFileSystemEntries(const Path, SearchPattern: string): TArray<string>;
        overload; static;
    class function GetFileSystemEntries(
      const Path, SearchPattern: string;
      const SearchOption: TSearchOption
    ): TArray<string>; overload; static;
    /// The working directory, one for the whole process.
    class function GetCurrentDirectory: string; static;
    /// Changes the working directory of the whole process. Raises `EInvalidOperation` outside the
    /// main isolate.
    class procedure SetCurrentDirectory(const Path: string); static;
  end;
