type
  // docs/spec/stdlib/System.IOUtils/TPath.md
  /// Takes paths apart and puts them together. On Windows `\` and `/` separate the parts; elsewhere
  /// only `/` does. Nothing here asks the file system, so a path need not exist.
  ///
  /// ```pascal
  /// uses System.IOUtils;
  ///
  /// WriteLn(TPath.GetFileNameWithoutExtension('logs/app.log')); // => app
  /// WriteLn(TPath.ChangeExtension('logs/app.log', 'txt'));      // => logs/app.txt
  /// ```
  TPath = record
  public
    /// `\` on Windows, `/` elsewhere.
    class function DirectorySeparatorChar: Char; static;
    /// `/` on every target: Windows accepts both.
    class function AltDirectorySeparatorChar: Char; static;
    /// `:` on Windows, `/` elsewhere, where there are no drives.
    class function VolumeSeparatorChar: Char; static;
    /// The separator of the paths of a list such as `PATH`: `;` on Windows, `:` elsewhere.
    class function PathSeparator: Char; static;
    /// `.`.
    class function ExtensionSeparatorChar: Char; static;
    /// `Path2` after `Path1` with one separator between them. A rooted `Path2` replaces `Path1`, so
    /// this does not keep a name from outside in a directory: `TDirectoryScope` of `Puy.Paths`
    /// does. `.` and `..` are kept.
    class function Combine(const Path1, Path2: string): string; overload; static;
    class function Combine(const Path1, Path2, Path3: string): string; overload; static;
    /// The directory without the separator at its end; empty without one.
    class function GetDirectoryName(const FileName: string): string; static;
    /// The name after the last separator.
    class function GetFileName(const FileName: string): string; static;
    /// The name without its extension. Only the last extension goes: `a.tar` of `a.tar.gz`.
    class function GetFileNameWithoutExtension(const FileName: string): string; static;
    /// The extension with its `.`: `.gz` of `a.tar.gz`. Empty without one; the whole of a name such
    /// as `.bashrc`.
    class function GetExtension(const FileName: string): string; static;
    /// `Path` with its extension replaced, or added when it has none. `Extension` may be written
    /// with or without its `.`.
    class function ChangeExtension(const Path, Extension: string): string; static;
    /// Whether `GetExtension` is not empty.
    class function HasExtension(const Path: string): Boolean; static;
    /// Whether `Path` starts at a root: a separator, or on Windows a drive (`C:`,
    /// `\\server\share`).
    class function IsPathRooted(const Path: string): Boolean; static;
    /// The root that `Path` starts at: `/`, or on Windows also `C:\`, `C:` or `\\server\share\`.
    /// Empty for a relative path.
    class function GetPathRoot(const Path: string): string; static;
    /// The absolute path, relative to the working directory. `.` and `..` are resolved by the names
    /// alone; `TFilePath.Resolve` of `Puy.Paths` follows symbolic links. Raises
    /// `EArgumentException` when `Path` is empty.
    class function GetFullPath(const Path: string): string; static;
    /// The directory for temporary files, without a separator added at its end. Empty where the
    /// host has none (WASI, the browser).
    class function GetTempPath: string; static;
    /// The home directory of the user. Empty where the host has none (WASI, the browser).
    class function GetHomePath: string; static;
  end;
