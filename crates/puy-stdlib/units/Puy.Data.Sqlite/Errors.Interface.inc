type
  // An error of SQLite (docs/spec/stdlib/Puy.Data.Sqlite/README.md 4). Code is SQLite's primary
  // result code (1 SQLITE_ERROR, …) and ExtendedCode its extended one (2067
  // SQLITE_CONSTRAINT_UNIQUE, …). The errors that Puy.Data has a class for are the children of
  // that class instead, with the same two codes.
  ESqliteError = class(EDbError)
  private
    FCode: Integer;
    FExtendedCode: Integer;
  public
    property Code: Integer read FCode;
    property ExtendedCode: Integer read FExtendedCode;
  end;

  // A constraint refused a change (SQLITE_CONSTRAINT).
  ESqliteConstraintError = class(EDbConstraintError)
  private
    FCode: Integer;
    FExtendedCode: Integer;
  public
    property Code: Integer read FCode;
    property ExtendedCode: Integer read FExtendedCode;
  end;

  // The database stayed locked for longer than TSqliteOptions.BusyTimeout (SQLITE_BUSY).
  ESqliteBusyError = class(EDbBusyError)
  private
    FCode: Integer;
    FExtendedCode: Integer;
  public
    property Code: Integer read FCode;
    property ExtendedCode: Integer read FExtendedCode;
  end;

  // The database cannot be opened, or the file is not a database (SQLITE_CANTOPEN,
  // SQLITE_NOTADB).
  ESqliteConnectionError = class(EDbConnectionError)
  private
    FCode: Integer;
    FExtendedCode: Integer;
  public
    property Code: Integer read FCode;
    property ExtendedCode: Integer read FExtendedCode;
  end;
