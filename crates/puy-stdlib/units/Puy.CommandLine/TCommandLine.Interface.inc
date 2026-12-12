type
  TCommandLineOutcome = (coOk, coHelp, coVersion, coError);

  // What TryParse found (docs/spec/stdlib/Puy.CommandLine/README.md 5): the arguments read
  // (coOk), a request for the help or the version, or errors. Text is what Parse writes (the
  // help, the version, or the errors with the usage); ExitCode is what Parse ends with.
  TCommandLineResult = record
    Outcome: TCommandLineOutcome;
    Text: string;
    ExitCode: Integer;
    // The errors of coError; Path is the argument ('--port', '<ROOT>', '' for none)
    Errors: TArray<TSerialError>;
  end;

  // A mistake in the type the arguments are read into (its members and attributes), raised
  // before the arguments are read.
  ECommandLineDefinitionError = class(Exception);

  // The arguments of a program read into a record or a class (docs/spec/stdlib/
  // Puy.CommandLine/README.md).
  TCommandLine = class sealed
  private
    class function Run<T>(
      const Args: TArray<string>;
      const Initial: T;
      HasInitial: Boolean;
      out Value: T;
      out Res: TCommandLineResult
    ): Boolean; static;
    class procedure Defaults<T>(
      const R: TSerialReader;
      const W: TSerialWriter;
      const Initial: T;
      HasInitial: Boolean
    ); static;
    class procedure Finish(const Res: TCommandLineResult); static;
  public
    // The arguments of the program: ParamStr(1) to ParamStr(ParamCount)
    class function Arguments: TArray<string>; static;
    // Reads the arguments; writes the help or the version to the standard output and ends the
    // program with exit code 0, or writes the errors to the standard error and ends it with 2.
    class function Parse<T>: T; overload; static;
    class function Parse<T>(const Args: TArray<string>): T; overload; static;
    class function Parse<T>(const Args: TArray<string>; const Initial: T): T; overload; static;
    // Reads the arguments without writing or ending the program: True and Value when they are
    // read, False and Res otherwise (Value is Default(T)).
    class function TryParse<T>(
      const Args: TArray<string>;
      out Value: T;
      out Res: TCommandLineResult
    ): Boolean; overload; static;
    class function TryParse<T>(
      const Args: TArray<string>;
      const Initial: T;
      out Value: T;
      out Res: TCommandLineResult
    ): Boolean; overload; static;
    // The text of --help
    class function Help<T>: string; static;
  end;
