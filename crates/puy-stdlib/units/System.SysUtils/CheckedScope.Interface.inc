// A directory held open on a file system that cannot hold one (docs/spec/stdlib/System.SysUtils/
// DirectoryScope.md 5): used by TDirectoryScope (Puy.Paths) and TMemoryFileSystem (Puy.Testing).

type
  // Internal to the standard library, for TCheckedScope. What the lookup of a name does with its
  // last part: gives it even if it is a link, goes on where a link points, or goes into it,
  // creating it and every directory missing on the way.
  TScopeLast = (slKeep, slFollow, slCreate);
  // An operation on the path that a name led to.
  TScopeWork = reference to procedure(const Path: string);

  // Internal to the standard library. An IDirectoryScope that finds where a name leads by asking
  // the file system about one part of it after the other, and then does the operation on the path
  // it found.
  TCheckedScope = class(TRefObject, IDirectoryScope)
  private
    FFS: IFileSystem;
    // The directory, without a separator at its end.
    FBase: string;
    FLinks: TScopeLinks;
    // `\` separates parts too: on Windows, and for a file system of a program, which may take it
    // for a separator on any target.
    FAnySeparator: Boolean;
    function SplitName(const Name: string): TArray<string>;
    function IsRooted(const Name: string): Boolean;
    function PathOf(const Parts: TArray<string>; Count: Integer): string;
    function PathOutside(const What, Name: string): string;
    function Resolve(const What, Name: string; Last: TScopeLast): string;
    procedure CheckOpen;
    procedure Perform(
      const What, Name: string;
      Last: TScopeLast;
      const Work: TScopeWork
    );
    function PermissionsFor(const What: string): IFileSystemPermissions;
    function LinksFor(const What: string): IFileSystemLinks;
  protected
    // Path must be a directory that FS names so.
    constructor Create(const FS: IFileSystem; const Path: string; Links: TScopeLinks);
    // The directory at Path, which a name led to, held open with the same rule for links.
    function Below(const Path: string): IDirectoryScope; virtual;
    // The same directory held open anew with the rule ALinks.
    function WithLinks(ALinks: TScopeLinks): IDirectoryScope; virtual;
    // What the failure E of the file system says, without the path in its message.
    function ReasonOf(const E: EInOutError): string; virtual;
    // The directory Path held open by FS itself if it can, or checked.
    class function OpenIn(
      const FS: IFileSystem;
      const Path: string;
      Links: TScopeLinks
    ): IDirectoryScope; static;
    // TDirectoryScope.DeleteTree in Scope, whose rule is Links. The host does it in its own.
    class procedure DeleteTreeIn(
      const Scope: IDirectoryScope;
      const Name: string;
      Links: TScopeLinks;
      CrossMounts: Boolean
    ); static;
  public
    // OpenIn of the file system in use, the installed one or the host's.
    class function OpenInUse(const Path: string; Links: TScopeLinks): IDirectoryScope; static;
    // What a part of a name (not `.` or `..`) has that Windows takes for something else than an
    // entry with this name, to say after "the name", or '': a drive or a stream, a separator, an
    // end it cuts off, a device.
    class function OddOnWindows(const Part: string): string; static;
    // Why a name led out: what the failure E of a scope (ekPathEscapes) says after the operation
    // and its name.
    class function EscapeReason(const E: EInOutError): string; static;
    function OpenFile(const Name: string; Mode: TFileOpenMode): IFileHandle;
    function CreateNewFile(
      const Name: string;
      const Permissions: TFilePermissions
    ): IFileHandle;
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
    procedure CreateSymLink(const Name, Target: string);
    function ReadLink(const Name: string): string;
    procedure CreateHardLink(const Name, Target: string);
    function IsRaceFree: Boolean; virtual;
    procedure Close;
    property Links: TScopeLinks read FLinks;
  end;
