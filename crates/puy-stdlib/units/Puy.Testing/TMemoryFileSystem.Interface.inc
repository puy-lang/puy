// ===== The in-memory file system (docs/spec/stdlib/Puy.Testing/README.md chapter 7) =====

type
  TMemoryFileSystem = class sealed(
    TRefObject,
    IFileSystem,
    IFileSystemPermissions,
    IFileSystemLinks,
    IFileSystemScopes,
    IFileSystemLocks
  )
  private
    type
      TNode = class(TRefObject)
      public
        Kind: TFileKind;
        Children: TDictionary<string, TNode>;
        Bytes: TArray<Byte>;
        // What a symbolic link points to, as given.
        Target: string;
        Permissions: TFilePermissions;
        UserId: Cardinal;
        GroupId: Cardinal;
        Inode: UInt64;
        // Its names (hard links).
        LinkCount: UInt64;
        Created: Int64;
        Accessed: Int64;
        Modified: Int64;
        StatusChanged: Int64;
        // Who has the lock: one alone, or this many together.
        LockedAlone: Boolean;
        LockShares: Integer;
        constructor Create(AKind: TFileKind; const AInode: UInt64);
        destructor Destroy; override;
        function ReadOnly: Boolean;
        procedure CheckWritable(const Path: string);
        // The contents (the entries of a directory) changed.
        procedure Touch(const AtTime: Int64);
        function FindChild(const Name: string): TNode;
        procedure AddChild(const Name: string; Node: TNode; const AtTime: Int64);
      end;
      // Numbers the nodes of a tree.
      TCounter = class(TRefObject)
      public
        Last: UInt64;
      end;
  private
    FRoot: TNode;
    FWorkingDirectory: string;
    FInodes: TCounter;
    // The file system whose directory this one has for its root (OpenScope); nil for one a
    // program made.
    FOwner: TMemoryFileSystem;
    constructor CreateAt(const Owner: TMemoryFileSystem; Root: TNode);
    // Whether Node is the owner's working directory or above it.
    function HoldsWorkingDirectory(Node: TNode): Boolean;
    function NewNode(Kind: TFileKind): TNode;
    // The names from the root to Path, with no `..` and no symbolic links (but the last one
    // itself without FollowLink); what is missing keeps the names given.
    function PathParts(const Path: string; FollowLink: Boolean = True): TArray<string>;
    // Gives them in Parts, and whether a link on the way points to something missing.
    function Walk(const Path: string; FollowLink: Boolean; out Parts: TArray<string>): Boolean;
    function DirectoryAt(
      const Parts: TArray<string>;
      Count: Integer;
      const Path: string;
      CreateMissing: Boolean = False
    ): TNode;
    function NodeAt(const Parts: TArray<string>; const Path: string): TNode;
    function IsWithin(const Parts, Directory: TArray<string>): Boolean;
    procedure Init(const WorkingDirectory: string);
  public
    constructor Create; overload;
    constructor Create(const WorkingDirectory: string); overload;
    function OpenFile(const Path: string; Mode: TFileOpenMode): IFileHandle;
    function GetInfo(const Path: string; FollowLink: Boolean): TFileSystemInfo;
    function ListDirectory(const Path: string): TArray<TFileSystemEntry>;
    procedure CreateDirectory(const Path: string; Recursive: Boolean);
    procedure RemoveDirectory(const Path: string);
    procedure RemoveFile(const Path: string);
    procedure Rename(const OldPath, NewPath: string);
    procedure CopyFile(const Source, Dest: string);
    procedure SetTime(const Path: string; Kind: TFileTimeKind; const Nanos: Int64);
    procedure SetReadOnly(const Path: string; ReadOnly: Boolean);
    function Canonicalize(const Path: string): string;
    procedure SetPermissions(const Path: string; const Permissions: TFilePermissions);
    procedure SetOwner(const Path: string; const UserId, GroupId: Int64; FollowLink: Boolean);
    function CreateNewFile(
      const Path: string;
      const Permissions: TFilePermissions
    ): IFileHandle;
    procedure CreateNewDirectory(const Path: string; const Permissions: TFilePermissions);
    procedure CreateSymLink(const Path, Target: string);
    function ReadLink(const Path: string): string;
    procedure CreateHardLink(const Path, Target: string);
    function OpenScope(const Path: string; Links: TScopeLinks): IDirectoryScope;
    function TryLock(const Path: string; Shared: Boolean): IFileLock;
  end;
