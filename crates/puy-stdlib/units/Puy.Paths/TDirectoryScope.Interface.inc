type
  // What is at a name, for TDirectoryScope.Move.
  TScopeUse = (suNone, suFree, suTaken);

  /// CrossMounts: also what is mounted below the tree goes.
  TDeleteTreeOption = (CrossMounts);
  TDeleteTreeOptions = set of TDeleteTreeOption;

  /// A directory held open, in which every name stays (docs/spec/stdlib/Puy.Paths/
  /// TDirectoryScope.md): neither `..` nor a symbolic link nor another program that replaces a
  /// directory meanwhile leads an operation out of it. For names a program does not trust: those
  /// of uploads, of archives, of the root of a container. It does not keep the program itself from
  /// opening other files with TFile.
  ///
  /// The operations do what those of TFile and TDirectory do, with the same exceptions. A name is
  /// relative to the directory, `.` for itself; one that leads out is EInOutError with
  /// ekPathEscapes. The directory is closed when the last reference goes, or by Close.
  TDirectoryScope = class(TRefObject)
  private
    FScope: IDirectoryScope;
    FPath: string;
    FLinks: TScopeLinks;
    FIsRaceFree: Boolean;
    constructor CreateOver(const AScope: IDirectoryScope; const APath: string; ALinks: TScopeLinks);
    function Scope: IDirectoryScope;
    function OpenAs(const Op, Name: string; How: TFileOpenMode): TFileStream;
    function KeepOrCreate(const Op, Name: string; How: TFileOpenMode): TFileStream;
    function Look(const Name: string): TScopeUse;
  protected
    // Internal to the standard library: the lower layer of a directory that is open.
    class function LowerLayer(const Directory: TDirectoryScope): IDirectoryScope; static;
  public
    /// Holds the directory Path open, following links to it; it must exist. Links says which
    /// links the names in it may go through. FollowOutside, for a directory whose links are
    /// trusted, keeps only the names themselves from leading out.
    constructor Create(const Path: string; Links: TScopeLinks = TScopeLinks.InsideOnly);
    destructor Destroy; override;
    /// Closes the directory. The streams and the scopes opened in it stay open; every other use of
    /// this one is EInvalidOperation from now on.
    procedure Close;
    /// The directory Name held open by itself, with the same Links.
    function OpenScope(const Name: string): TDirectoryScope;

    /// Opens a file as TFile.Open does. The stream has no Handle.
    function Open(const Name: string; Mode: TFileMode): TFileStream; overload;
    function Open(const Name: string; Mode: TFileMode; Access: TFileAccess): TFileStream;
        overload;
    function OpenRead(const Name: string): TFileStream;
    /// Creates a file with exactly Permissions, as TFile.CreateNew.
    function CreateNew(const Name: string; const Permissions: TFilePermissions): TFileStream;
    /// The whole of a file, as in TFile.
    function ReadAllBytes(const Name: string): TBytes;
    procedure WriteAllBytes(const Name: string; const Bytes: TBytes);
    function ReadAllText(const Name: string): string; overload;
    function ReadAllText(const Name: string; const Encoding: TEncoding): string; overload;
    procedure WriteAllText(const Name, Contents: string); overload;
    procedure WriteAllText(const Name, Contents: string; const Encoding: TEncoding); overload;

    /// Whether there is a file, a directory or anything else that Name can be used for: False too
    /// for a name that leads out. Without FollowLink, a link itself counts.
    function Exists(const Name: string; FollowLink: Boolean = True): Boolean;
    function GetInfo(const Name: string; FollowLink: Boolean = True): TFileSystemInfo;
    /// The entries of a directory (`.` for the one held open), sorted by name in the order of the
    /// code points. A link is itself, whatever it points to.
    function GetEntries(const Name: string): TArray<TFileSystemEntry>;

    /// Creates a directory with its missing parents; an existing one is not an error.
    procedure CreateDirectory(const Name: string);
    /// Creates a directory with exactly Permissions, as TDirectory.CreateNew.
    procedure CreateNewDirectory(const Name: string; const Permissions: TFilePermissions);
    /// Deletes a file, or a link itself.
    procedure DeleteFile(const Name: string);
    /// Deletes an empty directory.
    procedure DeleteDirectory(const Name: string);
    /// Deletes a directory with everything in it; a file or a link itself is deleted alone. No link
    /// is followed, not even with FollowOutside.
    ///
    /// What cannot be deleted stays, with the directories above it. The rest goes, and then the
    /// first failure is raised. That goes for another file system mounted below, too: its contents
    /// stay unless Options has CrossMounts, and the directory it is mounted on stays in any case.
    /// WASI, and an installed file system without device numbers, do not tell mounts apart: there
    /// their contents go. A cancellation leaves the rest of the tree.
    procedure DeleteTree(const Name: string; Options: TDeleteTreeOptions = []);
    /// Renames or moves a file, a directory or a link itself. Anything already at NewName is
    /// EInOutError with ekAlreadyExists.
    procedure Move(const OldName, NewName: string);

    /// Creates the link Name to Target, which is stored as given and not checked: a link that
    /// leads out can be created, but not gone through.
    procedure CreateSymLink(const Name, Target: string);
    function GetSymLinkTarget(const Name: string): string;
    /// Creates the hard link Name: another name of the file Target, which is a name in the
    /// directory too, so that nothing outside gets a name inside. If Target is a link, the link
    /// itself gets the name.
    procedure CreateHardLink(const Name, Target: string);
    procedure SetPermissions(const Name: string; const Permissions: TFilePermissions);
    /// -1 leaves the user or the group as it is.
    procedure SetOwner(
      const Name: string;
      const UserId, GroupId: Int64;
      FollowLink: Boolean = True
    );
    procedure SetLastWriteInstant(const Name: string; const LastWriteInstant: TInstant);

    /// The path given to Create; for one of OpenScope, joined with the name.
    property Path: string read FPath;
    property Links: TScopeLinks read FLinks;
    /// Whether an operation stays in the directory even if another program replaces directories
    /// with links meanwhile. False with FollowOutside, and where the names are checked one part
    /// at a time and links may be on the way: for an installed file system without
    /// IFileSystemScopes, and for an embedder's that holds no directory open.
    property IsRaceFree: Boolean read FIsRaceFree;
  end;
