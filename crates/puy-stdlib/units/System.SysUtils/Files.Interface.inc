// Files, directories and file names (docs/spec/stdlib/System.SysUtils/Files.md). The
// separators of file names are the target's, found at run time: on Windows `\` and `/` separate
// the parts and `:` ends a drive; elsewhere only `/` separates.

type
  // Children of EInOutError (Puy only; Delphi's are not), with the ErrorKind ekNotFound and the
  // ErrorCode of the host.
  /// A file that `TFile` of `System.IOUtils` did not find. Its `ErrorKind` is `ekNotFound`.
  EFileNotFoundException = class(EInOutError);
  /// A directory that `TFile` or `TDirectory` of `System.IOUtils` did not find. Its `ErrorKind` is
  /// `ekNotFound`.
  EDirectoryNotFoundException = class(EInOutError);

/// The separator of the parts of a path: `\` on Windows, `/` elsewhere. On Windows the functions of
/// this unit take `/` for a separator too.
function PathDelim: string;
/// The end of a drive: `:` on Windows, empty elsewhere.
function DriveDelim: string;
/// The separator of the paths of a list such as `PATH`: `;` on Windows, `:` elsewhere.
function PathSep: string;

/// The position in `S`, from 1, of the last character that is one of `Delimiters`; 0 if none.
function LastDelimiter(const Delimiters, S: string): Integer;
/// Whether `S[Index]` separates the parts of a path. `False` for an index outside `S`.
function IsPathDelimiter(const S: string; Index: Integer): Boolean;
/// `S` with a separator at its end. An empty `S` becomes the separator, the root.
function IncludeTrailingPathDelimiter(const S: string): string;
/// `S` without the separator at its end; only one is removed.
function ExcludeTrailingPathDelimiter(const S: string): string;
/// The drive on Windows (`C:`, `\\server\share`); empty elsewhere.
function ExtractFileDrive(const FileName: string): string;
/// The directory with the separator at its end: `/a/` of `/a/b.txt`. Empty without a directory.
function ExtractFilePath(const FileName: string): string;
/// The directory without the separator at its end: `/a` of `/a/b.txt`. The separator of a root
/// stays.
function ExtractFileDir(const FileName: string): string;
/// What follows the last separator: `b.txt` of `/a/b.txt`.
function ExtractFileName(const FileName: string): string;
/// The extension with its `.`: `.gz` of `a.tar.gz`. Empty without one; the whole of a name such as
/// `.bashrc`.
function ExtractFileExt(const FileName: string): string;
/// `FileName` with `Extension`, which has its own `.`, in place of its extension, or added when it
/// has none.
function ChangeFileExt(const FileName, Extension: string): string;
/// The name of `FileName` in the directory `Path`.
function ChangeFilePath(const FileName, Path: string): string;
/// The absolute path of `FileName`, relative to the working directory. `.` and `..` are resolved by
/// the names alone: the file need not exist, and symbolic links are not followed.
function ExpandFileName(const FileName: string): string;

/// Whether there is a file, or anything else that is not a directory. `False` also when it cannot
/// be asked, as for want of permission. Without `FollowLink`, a symbolic link itself counts,
/// wherever it points.
///
/// On a target without files, or when the host does not permit them, this and the other functions
/// for files and directories raise `ENotSupportedException`.
function FileExists(const FileName: string; FollowLink: Boolean = True): Boolean;
/// Whether there is a directory. Without `FollowLink`, a symbolic link to one does not count.
function DirectoryExists(const Directory: string; FollowLink: Boolean = True): Boolean;
/// Deletes a file, or a symbolic link itself. Returns `False` when it fails, also for a file that
/// does not exist or a directory; `TFile.Delete` raises an exception with the reason.
function DeleteFile(const FileName: string): Boolean;
/// Renames or moves a file or a directory. An existing file `NewName` is replaced, on Windows too;
/// an installed `IFileSystem` may refuse instead. Returns `False` when it fails.
function RenameFile(const OldName, NewName: string): Boolean;
/// Creates one directory. Returns `False` when its parent is missing, when it exists already, and
/// when it fails otherwise.
function CreateDir(const Dir: string): Boolean;
/// Creates a directory with its missing parents. Returns `True` when it exists already, `False`
/// when it fails.
function ForceDirectories(const Dir: string): Boolean;
/// Deletes an empty directory. Returns `False` when it fails, also for one that is not empty.
function RemoveDir(const Dir: string): Boolean;

/// The working directory, one for the whole process; `/` when the host tells nothing of the OS.
/// Raises `EInOutError` when it was deleted.
function GetCurrentDir: string;
/// Changes the working directory of the whole process. Returns `False` when it fails. Raises
/// `EInvalidOperation` outside the main isolate.
function SetCurrentDir(const Dir: string): Boolean;

const
  // docs/spec/stdlib/System.Classes/TStream.md
  /// Opens an existing file to read. `TFileStream.Create` takes one of `fmOpenRead`, `fmOpenWrite`,
  /// `fmOpenReadWrite` and `fmCreate`. The `fmShare` modes can be added with `or` but have no
  /// effect: to lock a file, use `TFileLock` of `Puy.Paths`.
  fmOpenRead = $0000;
  fmOpenWrite = $0001;
  fmOpenReadWrite = $0002;
  fmShareCompat = $0000;
  fmShareExclusive = $0010;
  fmShareDenyWrite = $0020;
  fmShareDenyRead = $0030;
  fmShareDenyNone = $0040;
  /// With `fmCreate`: creates the file only if nothing is there yet, in one step; otherwise raises
  /// `EFCreateError` with `ekAlreadyExists`. No effect without `fmCreate`.
  fmExclusive = $0004;

// The file system a program installs in place of the host's (docs/spec/stdlib/System.SysUtils/
// FileSystem.md; Puy only). While one is installed, the file functions of System.SysUtils,
// TFileStream (System.Classes), System.IOUtils and TFilePath (Puy.Paths) call it instead of the
// host's file system: they look at TFileSystem.Installed before each call of their Rust parts,
// which only know the host. In System.SysUtils, not Puy.*, because those System.* units use it
// (requirements §8.1).

type
  /// What a path names. `fkOther` is a device, a socket or a named pipe.
  TFileKind = (fkFile, fkDirectory, fkSymLink, fkOther);

  /// One permission bit of a file on Unix. `Ord` is the position of the bit in the number that Unix
  /// tools write in octal: `[fpOwnerRead, fpOwnerWrite, fpGroupRead, fpOtherRead]` is 644.
  TFilePermission = (
    fpOtherExecute,
    fpOtherWrite,
    fpOtherRead,
    fpGroupExecute,
    fpGroupWrite,
    fpGroupRead,
    fpOwnerExecute,
    fpOwnerWrite,
    fpOwnerRead,
    fpSticky,
    fpSetGroupId,
    fpSetUserId
  );
  TFilePermissions = set of TFilePermission;

  /// The attributes of a path. The times are nanoseconds since 1970-01-01 (UTC). What the file
  /// system does not keep has its `Has` field `False`: each time, and everything after `Created` on
  /// Windows, WASI and in the browser.
  TFileSystemInfo = record
    Kind: TFileKind;
    Size: Int64;
    ReadOnly: Boolean;
    HasModified: Boolean;
    Modified: Int64;
    HasAccessed: Boolean;
    Accessed: Int64;
    HasCreated: Boolean;
    Created: Int64;
    HasPermissions: Boolean;
    Permissions: TFilePermissions;
    HasStatusChanged: Boolean;
    /// When the contents or the attributes last changed (ctime of Unix), not the creation time. No
    /// program can set it, so it moves even when `Modified` is put back.
    StatusChanged: Int64;
    HasIdentity: Boolean;
    /// Two paths with the same `Device` and `Inode` name one file, which has `LinkCount` names.
    Device: UInt64;
    Inode: UInt64;
    LinkCount: UInt64;
    HasOwner: Boolean;
    UserId: Cardinal;
    GroupId: Cardinal;
  end;

  /// One entry of a directory. `Name` is without the path.
  TFileSystemEntry = record
    Name: string;
    Kind: TFileKind;
  end;

  /// How to open a file.
  ///
  /// - `omRead`, `omWrite`, `omReadWrite`: the file must exist.
  /// - `omCreate`: creates it to read and write, and empties an existing one.
  /// - `omCreateNew`: creates it in one step with refusing anything that exists
  ///   (`ekAlreadyExists`).
  /// - `omOpenOrCreate`: creates it if it is missing, and keeps the contents of an existing one.
  ///
  /// An `IFileSystem` that does not know a mode must raise `ENotSupportedException`.
  TFileOpenMode = (omRead, omWrite, omReadWrite, omCreate, omCreateNew, omOpenOrCreate);

  /// Where `IFileHandle.Seek` counts from.
  TFileSeekOrigin = (fsoBeginning, fsoCurrent, fsoEnd);

  /// Which time `IFileSystem.SetTime` sets.
  TFileTimeKind = (ftCreation, ftLastAccess, ftLastWrite);

  /// A file that an `IFileSystem` opened. Programs use the streams of `System.Classes`; implement
  /// this for a file system of your own. A failure is an `EInOutError` with its `ErrorKind`.
  IFileHandle = interface
    /// At most `Count` bytes from the position on; fewer near the end of the file, none at it.
    function Read(Count: Integer): TArray<Byte>;
    /// Writes `Count` bytes from `Bytes[Offset]` on. The callers check the range.
    procedure Write(const Bytes: TArray<Byte>; Offset, Count: Integer);
    /// Moves the position and returns it. The callers check that it is not before the start.
    function Seek(const Offset: Int64; Origin: TFileSeekOrigin): Int64;
    function GetSize: Int64;
    /// Cuts the file, or extends it with zeros, to `Size` bytes. The position stays.
    procedure SetSize(const Size: Int64);
    procedure Flush;
    /// Called once, when the stream on the file is closed.
    procedure Close;
  end;

  /// A file system to use in place of the host's (`TFileSystem.Install`), for tests or for files
  /// that are not on a disk. `TMemoryFileSystem` of `Puy.Testing` is one.
  ///
  /// Each method is one operation. A failure is an `EInOutError` with its `ErrorKind`, `ekNotFound`
  /// for a missing path. Paths come as the program wrote them, relative ones too. File functions
  /// called from inside it come back to it: use `TFileSystem.Host` for the files of the host.
  IFileSystem = interface
    function OpenFile(const Path: string; Mode: TFileOpenMode): IFileHandle;
    /// With `FollowLink`, the attributes of what a symbolic link points to. A missing path is an
    /// `EInOutError` with `ekNotFound`, not the `EFileNotFoundException` of `TFile`.
    function GetInfo(const Path: string; FollowLink: Boolean): TFileSystemInfo;
    /// The entries of a directory, in any order and without `.` and `..`.
    function ListDirectory(const Path: string): TArray<TFileSystemEntry>;
    /// With `Recursive`, creates the missing parents too, and an existing directory is not an
    /// error.
    procedure CreateDirectory(const Path: string; Recursive: Boolean);
    /// Removes an empty directory.
    procedure RemoveDirectory(const Path: string);
    /// Removes a file, or a symbolic link itself.
    procedure RemoveFile(const Path: string);
    procedure Rename(const OldPath, NewPath: string);
    /// Copies the contents of a file, replacing `Dest`. `EInOutError` when both are one file.
    procedure CopyFile(const Source, Dest: string);
    /// Sets a time, in nanoseconds since 1970-01-01 (UTC).
    procedure SetTime(const Path: string; Kind: TFileTimeKind; const Nanos: Int64);
    procedure SetReadOnly(const Path: string; ReadOnly: Boolean);
    /// The absolute path, with every symbolic link, `.` and `..` resolved.
    function Canonicalize(const Path: string): string;
  end;

  /// What a file system that keeps permission bits and owners implements besides `IFileSystem`; on
  /// one without it, `TFile` raises `ENotSupportedException`. `TFileSystem.Host` always has it, and
  /// raises `ENotSupportedException` where the OS has none.
  IFileSystemPermissions = interface
    /// Replaces all the permission bits of a file or a directory. A symbolic link is followed.
    procedure SetPermissions(const Path: string; const Permissions: TFilePermissions);
    /// Sets the owner; -1 leaves the user or the group as it is. Without `FollowLink`, a symbolic
    /// link itself is changed.
    procedure SetOwner(const Path: string; const UserId, GroupId: Int64; FollowLink: Boolean);
    /// Creates a file with exactly `Permissions`, in one step with refusing anything that exists
    /// (`ekAlreadyExists`): at no moment may others see it with more. The file returned can be read
    /// and written, even if `Permissions` let nobody write.
    function CreateNewFile(
      const Path: string;
      const Permissions: TFilePermissions
    ): IFileHandle;
    /// Creates a directory in the same way. Its parent must exist.
    procedure CreateNewDirectory(const Path: string; const Permissions: TFilePermissions);
  end;

  /// What a file system with links implements besides `IFileSystem`; on one without it, `TFile`
  /// raises `ENotSupportedException`. One that has only symbolic links raises that in
  /// `CreateHardLink`.
  IFileSystemLinks = interface
    /// Creates the symbolic link `Path` that points to `Target`, which need not exist. Anything
    /// already at `Path` is an `EInOutError` with `ekAlreadyExists`.
    procedure CreateSymLink(const Path, Target: string);
    /// What the symbolic link `Path` points to, as stored in it. A path that is not a link is an
    /// `EInOutError`.
    function ReadLink(const Path: string): string;
    /// Creates `Path` as another name of the file `Target`, or of the symbolic link itself if it is
    /// one. A directory is an `EInOutError` with `ekIsDirectory`, anything already at `Path` one
    /// with `ekAlreadyExists`.
    procedure CreateHardLink(const Path, Target: string);
  end;

  /// The symbolic links that a name in a directory held open (IDirectoryScope) may go through:
  /// only relative ones that lead to a place in the directory, none, or all of them wherever they
  /// lead. The last is only for a directory whose links are trusted.
  TScopeLinks = (InsideOnly, NoLinks, FollowOutside);

  // docs/spec/stdlib/System.SysUtils/DirectoryScope.md
  /// A directory held open, in which every name stays: the lower layer of `TDirectoryScope`
  /// (`Puy.Paths`), which programs use. The operations are those of `IFileSystem` with names in the
  /// directory, `.` for itself. A name that leads out is an `EInOutError` with `ekPathEscapes`, and
  /// nothing outside is touched.
  IDirectoryScope = interface
    /// omCreateNew does not follow a link of the name, as in IFileSystem.
    function OpenFile(const Name: string; Mode: TFileOpenMode): IFileHandle;
    function CreateNewFile(
      const Name: string;
      const Permissions: TFilePermissions
    ): IFileHandle;
    /// The directory Name held open, with the same rule for links.
    function OpenScope(const Name: string): IDirectoryScope;
    function GetInfo(const Name: string; FollowLink: Boolean): TFileSystemInfo;
    function ListDirectory(const Name: string): TArray<TFileSystemEntry>;
    procedure CreateDirectory(const Name: string; Recursive: Boolean);
    procedure CreateNewDirectory(const Name: string; const Permissions: TFilePermissions);
    procedure RemoveDirectory(const Name: string);
    procedure RemoveFile(const Name: string);
    procedure Rename(const OldName, NewName: string);
    procedure SetTime(const Name: string; Kind: TFileTimeKind; const Nanos: Int64);
    procedure SetPermissions(const Name: string; const Permissions: TFilePermissions);
    procedure SetOwner(const Name: string; const UserId, GroupId: Int64; FollowLink: Boolean);
    /// Target is stored as given: a link that leads out can be created, but not gone through.
    procedure CreateSymLink(const Name, Target: string);
    function ReadLink(const Name: string): string;
    /// Target is a name in the directory too, and a link there is not followed.
    procedure CreateHardLink(const Name, Target: string);
    /// Whether no program can lead an operation out by replacing directories with links meanwhile.
    function IsRaceFree: Boolean;
    /// Called once when the directory is not used any more; what was opened in it stays open.
    procedure Close;
  end;

  /// What a file system that can hold a directory open implements besides IFileSystem. For one
  /// without it, and for one whose OpenScope raises ENotSupportedException, the standard library
  /// checks the names one part at a time itself, and other programs can come in between.
  IFileSystemScopes = interface
    /// Follows links to Path. Path must be a directory.
    function OpenScope(const Path: string; Links: TScopeLinks): IDirectoryScope;
  end;

  /// The lock of a file, which IFileSystemLocks.TryLock gave.
  IFileLock = interface
    /// Called once when the lock is not used any more. The file stays.
    procedure Release;
  end;

  /// What a file system with locks implements besides IFileSystem, for TFileLock (Puy.Paths), which
  /// programs use. TFileLock raises ENotSupportedException on an installed file system without it.
  IFileSystemLocks = interface
    /// Takes the lock of a file without waiting: nil while someone else has it. The file is
    /// created if it does not exist, and keeps its contents if it does. With Shared, any number
    /// may have the lock at once, but not together with one who has it alone, and a file that
    /// exists need only be readable. The other failures are those of IFileSystem.OpenFile.
    function TryLock(const Path: string; Shared: Boolean): IFileLock;
  end;

  /// Chooses the file system that the file functions of `System.SysUtils`, `System.Classes`,
  /// `System.IOUtils` and `Puy.Paths` use in this isolate (Puy only). A new isolate starts with
  /// that of the host. The protected methods are internal to the standard library.
  TFileSystem = class
  protected
    class function WrapHostFile(const Handle: TFileHandle): IFileHandle; static;
    // The kind numbers used at the native boundary (1 a file, 2 a directory, ...).
    class function NativeOfFileKind(Kind: TFileKind): Integer; static;
    // The permission bits used at the native boundary (those of a mode of Unix).
    class function NativeOfPermissions(const Permissions: TFilePermissions): Integer; static;
    // EArgumentException unless Id is a user or a group, or -1 for no change.
    class procedure CheckOwnerId(const Id: Int64); static;
    // EArgumentException for a name in an IDirectoryScope that is empty or has a NUL and, with
    // ForEntry, for one that ends in `.` or `..`, which name no entry to remove or move.
    // AnySeparator: `\` separates parts on every target.
    class procedure CheckScopeName(
      const Name: string;
      ForEntry: Boolean = False;
      AnySeparator: Boolean = False
    ); static;
    // The host's handle of a scope that the host's file system holds open, for the units that
    // hand the directory to the OS; nil for any other.
    class function HostScopeHandle(const Scope: IDirectoryScope): TScopeHandle; static;
  public
    /// Uses `FS` in place of the host's files until `Uninstall`, or the end of the isolate. Files
    /// that are open already are not affected.
    class procedure Install(const FS: IFileSystem); static;
    /// Goes back to the files of the host.
    class procedure Uninstall; static;
    /// The installed file system; `nil` while that of the host is used.
    class function Installed: IFileSystem; static;
    /// The file system of the host, whether or not another is installed.
    class function Host: IFileSystem; static;
  end;
