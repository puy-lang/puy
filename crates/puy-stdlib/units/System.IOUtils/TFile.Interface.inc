type
  /// How `TFile.Open` opens a file. One that it creates or empties is open to read and write,
  /// whatever the `TFileAccess`.
  ///
  /// - `fmCreateNew`: creates it, and raises `EInOutError` (`ekAlreadyExists`) when anything is
  ///   there. The check and the creation are one step, so of several processes only one succeeds:
  ///   it can serve as a lock file.
  /// - `fmCreate`: creates it, or empties an existing one.
  /// - `fmOpen`: opens an existing one.
  /// - `fmOpenOrCreate`: opens an existing one as it is with the `TFileAccess`, or creates it.
  /// - `fmTruncate`: opens an existing one and empties it.
  /// - `fmAppend`: opens an existing one only to write, from its end on, or creates it.
  TFileMode = (fmCreateNew, fmCreate, fmOpen, fmOpenOrCreate, fmTruncate, fmAppend);
  /// What `TFile.Open` opens an existing file for.
  TFileAccess = (faRead, faWrite, faReadWrite);
  /// The attributes of a file that Puy has on every target. On Unix `faReadOnly` is a file that
  /// nobody may write. `faNormal` is a file with none of the others.
  TFileAttribute = (faReadOnly, faDirectory, faSymLink, faNormal);
  TFileAttributes = set of TFileAttribute;

  /// Reads the lines of a file one after the other: what `for ... in TFile.ReadLines(...)` uses.
  TFileLineEnumerator = class(TRefObject)
  private
    FStream: TFileStream;
    FEncoding: TEncoding;
    FWide: Boolean;
    FBigEndian: Boolean;
    FBuffer: TBytes;
    FPos: Integer;
    FLen: Integer;
    FSkipLF: Boolean;
    FStarted: Boolean;
    FCurrent: string;
    function Fill: Boolean;
    function UnitAt(P: Integer): Integer;
  public
    constructor Create(const AStream: TFileStream; const AEncoding: TEncoding);
    function MoveNext: Boolean;
    property Current: string read FCurrent;
  end;

  /// The lines of a file, read while they are enumerated. A second enumeration opens the file again
  /// and starts over.
  TFileLines = class(TRefObject)
  private
    FPath: string;
    FEncoding: TEncoding;
    FFirst: TFileStream;
  public
    constructor Create(const APath: string; const AEncoding: TEncoding; const AFirst: TFileStream);
    function GetEnumerator: TFileLineEnumerator;
  end;

  // docs/spec/stdlib/System.IOUtils/TFile.md
  /// Reads, writes, copies and deletes whole files. Text is UTF-8 unless an encoding is given.
  ///
  /// A missing file raises `EFileNotFoundException`, and a missing directory for a file to write
  /// `EDirectoryNotFoundException`. Both are `EInOutError`, which any other failure raises with the
  /// reason in `ErrorKind`; opening, reading and writing raise the exceptions of `TFileStream`. An
  /// empty path is `EArgumentException`.
  ///
  /// ```pascal no-run
  /// uses System.IOUtils;
  ///
  /// TFile.WriteAllText('notes.txt', 'one'#10'two'#10);
  /// for var Line in TFile.ReadLines('notes.txt') do
  ///   WriteLn(Line);
  /// ```
  TFile = record
  public
    /// Whether there is a file, or anything else that is not a directory. Without `FollowLink`, a
    /// symbolic link itself counts, wherever it points.
    class function Exists(const Path: string; FollowLink: Boolean = True): Boolean; static;
    /// The whole file. Pipes and files such as those of `/proc`, which report the size 0, are read
    /// to their end too.
    class function ReadAllBytes(const Path: string): TBytes; static;
    /// Writes the whole file, replacing an existing one.
    class procedure WriteAllBytes(const Path: string; const Bytes: TBytes); static;
    /// The whole file as text. A byte order mark at its start tells UTF-8 or UTF-16, and is left
    /// out; without one, the file is read as UTF-8. Invalid bytes become U+FFFD.
    class function ReadAllText(const Path: string): string; overload; static;
    /// The whole file as text in `Encoding`, without the byte order mark of that encoding.
    class function ReadAllText(const Path: string; const Encoding: TEncoding): string; overload;
        static;
    /// Writes the whole file in UTF-8 without a byte order mark, replacing an existing one.
    class procedure WriteAllText(const Path, Contents: string); overload; static;
    /// Writes the whole file in `Encoding`, starting with its byte order mark: `TEncoding.UTF8`
    /// writes one, `TEncoding.Default` does not.
    class procedure WriteAllText(const Path, Contents: string; const Encoding: TEncoding);
        overload; static;
    /// Adds text at the end of the file in UTF-8. Creates the file when it is missing.
    class procedure AppendAllText(const Path, Contents: string); overload; static;
    /// Adds text at the end of the file in `Encoding`, without a byte order mark even in a new
    /// file.
    class procedure AppendAllText(const Path, Contents: string; const Encoding: TEncoding);
        overload; static;
    /// The lines of the file, without their line breaks (CR LF, LF or CR). A line break at the end
    /// of the file starts no further line. `ReadLines` does not hold the whole file in memory.
    class function ReadAllLines(const Path: string): TArray<string>; overload; static;
    class function ReadAllLines(const Path: string; const Encoding: TEncoding): TArray<string>;
        overload; static;
    /// Writes each line followed by `sLineBreak`, as `WriteAllText`.
    class procedure WriteAllLines(const Path: string; const Contents: TArray<string>); overload;
        static;
    class procedure WriteAllLines(
      const Path: string;
      const Contents: TArray<string>;
      const Encoding: TEncoding
    ); overload; static;
    /// The lines of the file as `ReadAllLines` gives them, read while they are enumerated. The file
    /// is opened at once, so a missing one raises here, and closed at the end of the enumeration.
    class function ReadLines(const Path: string): TFileLines; overload; static;
    class function ReadLines(const Path: string; const Encoding: TEncoding): TFileLines;
        overload; static;
    /// Deletes a file, or a symbolic link itself. Raises `EInOutError` when the file does not exist
    /// (`ekNotFound`; not the `EFileNotFoundException` of the other methods) or is a directory.
    class procedure Delete(const Path: string); static;
    /// Copies the contents of a file. Raises `EInOutError` when both names are the same file, and,
    /// unless `Overwrite`, when anything is at `DestFileName` (`ekAlreadyExists`).
    class procedure Copy(
      const SourceFileName, DestFileName: string;
      Overwrite: Boolean = False
    ); static;
    /// Renames or moves a file, within one file system. Raises `EInOutError` (`ekAlreadyExists`)
    /// when anything is at `DestFileName`: it never replaces it. `RenameFile` does.
    class procedure Move(const SourceFileName, DestFileName: string); static;
    /// Creates a file, or empties an existing one, to read and write.
    class function Create(const Path: string): TFileStream; static;
    /// Opens a file to read and write; with `fmAppend`, to write.
    class function Open(const Path: string; Mode: TFileMode): TFileStream; overload; static;
    class function Open(const Path: string; Mode: TFileMode; Access: TFileAccess): TFileStream;
        overload; static;
    /// Creates a file with exactly `Permissions`, whatever the umask, to read and write (Puy only).
    /// At no moment may others see it with more, unlike with `SetPermissions` after creating it:
    /// use it for secrets. The OS may leave out `fpSetGroupId` without an error. Anything already
    /// at `Path` raises `EInOutError` with `ekAlreadyExists`. Raises `ENotSupportedException` where
    /// files have no permission bits (Windows, WASI, the browser).
    class function CreateNew(
      const Path: string;
      const Permissions: TFilePermissions
    ): TFileStream; static;
    /// Opens an existing file to read.
    class function OpenRead(const Path: string): TFileStream; static;
    /// Opens a file to write from its start on, creating a missing one. It does not empty the file:
    /// what is not overwritten stays.
    class function OpenWrite(const Path: string): TFileStream; static;
    /// The size in bytes.
    class function GetSize(const Path: string): Int64; static;
    /// The attributes of a file or a directory. Without `FollowLink`, those of a symbolic link
    /// itself, with `faSymLink`.
    class function GetAttributes(const Path: string; FollowLink: Boolean = True): TFileAttributes;
        static;
    /// Sets or clears `faReadOnly`. The other attributes are ignored.
    class procedure SetAttributes(const Path: string; const Attributes: TFileAttributes); static;
    /// Everything the file system keeps about a file or a directory, asked of it once (Puy only).
    /// Without `FollowLink`, about a symbolic link itself.
    class function GetInfo(const Path: string; FollowLink: Boolean = True): TFileSystemInfo;
        static;
    /// The permission bits of Unix (Puy only). Raises `ENotSupportedException` where files have
    /// none (Windows, WASI, the browser).
    class function GetPermissions(
      const Path: string;
      FollowLink: Boolean = True
    ): TFilePermissions; static;
    /// Replaces all the permission bits; a symbolic link is followed (Puy only). To add one:
    /// `TFile.SetPermissions(P, TFile.GetPermissions(P) + [TFilePermission.fpOwnerExecute])`.
    /// Raises `ENotSupportedException` where files have none.
    class procedure SetPermissions(const Path: string; const Permissions: TFilePermissions);
        static;
    /// Sets the owner by the numbers of a user and a group, on Unix (Puy only); -1 leaves one as it
    /// is. The OS may clear `fpSetUserId` and `fpSetGroupId`, so set the permissions afterwards.
    /// Raises `ENotSupportedException` where files have no owner.
    class procedure SetOwner(
      const Path: string;
      const UserId, GroupId: Int64;
      FollowLink: Boolean = True
    ); static;
    /// Creates the symbolic link `Link` to `Target`, which need not exist. A relative `Target`
    /// starts at the directory of `Link`, not at the working directory. `Target` is stored as
    /// given, but on Windows with `\` for `/`. On Windows this needs a right that ordinary users
    /// lack without the developer mode, and a link to a directory must be made after the directory.
    /// Raises `EInOutError` (`ekAlreadyExists`) when anything is at `Link`,
    /// `ENotSupportedException` in the browser, and on WASI `EInOutError` for an absolute `Target`
    /// that the host refuses.
    class procedure CreateSymLink(const Link, Target: string); static;
    /// What the symbolic link `Path` points to, as stored in it, neither made absolute nor followed
    /// further; `TFilePath.Resolve` does both. Raises `EInOutError` when `Path` is not a link.
    class function GetSymLinkTarget(const Path: string): string; static;
    /// Creates the hard link `Link`: another name of the file `Target`, which must exist. Both are
    /// then one file, with one content, one time and one set of permissions, until each name is
    /// deleted. If `Target` is a symbolic link, the link itself gets the name, on every system.
    /// The two must be on one file system. Raises `EInOutError` when anything is at `Link`
    /// (`ekAlreadyExists`), when `Target` is a directory (`ekIsDirectory`), and where the file
    /// system has no hard links, and `ENotSupportedException` in the browser.
    class procedure CreateHardLink(const Link, Target: string); static;
    /// When the file was created, in the local time. `GetCreationTimeUtc` gives it in UTC, and
    /// `GetCreationInstant` as a point in time to the nanosecond. Raises `ENotSupportedException`
    /// when the file system does not keep it.
    class function GetCreationTime(const Path: string): TDateTime; static;
    /// When the file was last read, in the local time. Many systems update it rarely or never.
    class function GetLastAccessTime(const Path: string): TDateTime; static;
    /// When the contents of the file last changed, in the local time. To compare files use
    /// `GetLastWriteInstant`, which does not round and does not depend on the time zone.
    class function GetLastWriteTime(const Path: string): TDateTime; static;
    /// Sets the time in the local time, rounded to the millisecond. Raises `ENotSupportedException`
    /// except on Windows.
    class procedure SetCreationTime(const Path: string; const CreationTime: TDateTime); static;
    /// Sets the time in the local time, rounded to the millisecond.
    class procedure SetLastAccessTime(const Path: string; const LastAccessTime: TDateTime);
        static;
    /// Sets the time in the local time, rounded to the millisecond. A local time that comes twice
    /// when the clocks are put back is the earlier one.
    class procedure SetLastWriteTime(const Path: string; const LastWriteTime: TDateTime); static;
    class function GetCreationTimeUtc(const Path: string): TDateTime; static;
    class function GetLastAccessTimeUtc(const Path: string): TDateTime; static;
    class function GetLastWriteTimeUtc(const Path: string): TDateTime; static;
    class procedure SetCreationTimeUtc(const Path: string; const CreationTime: TDateTime); static;
    class procedure SetLastAccessTimeUtc(const Path: string; const LastAccessTime: TDateTime);
        static;
    class procedure SetLastWriteTimeUtc(const Path: string; const LastWriteTime: TDateTime);
        static;
    class function GetCreationInstant(const Path: string): TInstant; static;
    class function GetLastAccessInstant(const Path: string): TInstant; static;
    class function GetLastWriteInstant(const Path: string): TInstant; static;
    class procedure SetCreationInstant(const Path: string; const CreationInstant: TInstant);
        static;
    class procedure SetLastAccessInstant(const Path: string; const LastAccessInstant: TInstant);
        static;
    class procedure SetLastWriteInstant(const Path: string; const LastWriteInstant: TInstant);
        static;
  end;
