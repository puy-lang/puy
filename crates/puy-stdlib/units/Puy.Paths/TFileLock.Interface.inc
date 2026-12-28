type
  /// The lock of a file, which keeps a program from running twice (docs/spec/stdlib/Puy.Paths/
  /// TFileLock.md). Another process, and another TFileLock of this one, cannot take it meanwhile.
  /// The OS releases it when the process ends, also when it is killed.
  ///
  /// The file only stands for the lock: it is created if it does not exist, and stays afterwards.
  /// Do not delete it, or two programs may have the lock at once, and keep no data in it.
  ///
  /// The lock is released when the last reference goes, or by Release. Raises
  /// ENotSupportedException where there are no locks (WASI, and an installed file system without
  /// IFileSystemLocks).
  TFileLock = class(TRefObject)
  private
    FLock: IFileLock;
    FPath: string;
    constructor CreateOver(const ALock: IFileLock; const APath: string);
    class function Take(const Path: string; Shared: Boolean; out Lock: TFileLock): Boolean; static;
    class function WaitFor(const Path: string; Shared: Boolean): TFileLock; static;
  public
    destructor Destroy; override;
    /// Takes the lock if nobody has it, without waiting: False, and nil in Lock, if someone has.
    /// Other failures are EInOutError.
    class function TryAcquire(const Path: string; out Lock: TFileLock): Boolean; static;
    /// Waits for the lock, within the deadline of TTask.WithTimeout if there is one. It tries again
    /// and again, 100 ms apart at most, so those who wait do not get it in their order. Waiting
    /// for a lock that the program itself has does not end.
    class function Acquire(const Path: string): TFileLock; static;
    /// As TryAcquire, for a lock that any number may share, but not together with one who took it
    /// with TryAcquire or Acquire. The file need not be writable if it exists.
    class function TryAcquireShared(const Path: string; out Lock: TFileLock): Boolean; static;
    /// As Acquire, for a lock as of TryAcquireShared. While others keep sharing it, one who waits
    /// in Acquire may wait for ever.
    class function AcquireShared(const Path: string): TFileLock; static;
    /// Releases the lock; nothing the second time.
    procedure Release;
    /// The path of the file, as given.
    property Path: string read FPath;
  end;
