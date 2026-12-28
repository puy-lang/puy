program FileParts;

// Splits a file into numbered parts and joins them again: a command-line tool with subcommands,
// written with Puy.CommandLine.
//
//   puy run file_parts.pas split --size 1000 photo.jpg    writes photo.jpg.001, photo.jpg.002, ...
//   puy run file_parts.pas join -o copy.jpg photo.jpg.001 photo.jpg.002 ...
//   puy run file_parts.pas --help                         lists the subcommands
//   puy run file_parts.pas split --help                   the arguments of one subcommand
//   puy run file_parts.pas                                a demo on files in memory
//
// The exit code is 0 when it worked, 1 when a file cannot be read or written, and 2 when the
// command line is wrong. A file that exists is never replaced. What was written
// before a failure stays, so delete it before trying again.
//
// The subcommands are one level deep: Puy.CommandLine has no nested ones like `git remote add`.

uses
  Puy.CommandLine,
  Puy.Serialization,
  Puy.Testing,
  System.Classes,
  System.IOUtils,
  System.Math,
  System.SysUtils;

type
  TSplitCommand = class;
  TJoinCommand = class;

  // [SerialSubtypes] lists the subcommands: a class for each, named after the class (`split`,
  // `join`; [SerialTypeName] picks another name). The members of this class are the options that
  // every subcommand has, written before or after its name. The class is abstract, so a command
  // line without a subcommand is a mistake.
  [SerialSubtypes(TSplitCommand, TJoinCommand)]
  [Help('Split a file into parts and join them again.')]
  [Version('1.0.0')]
  TCommand = class abstract(TRefObject)
  protected
    procedure Report(const Line: string);
  public
    [Short('q'), Help('Print nothing but errors.')]
    Quiet: Boolean;
    procedure Run; virtual; abstract;
  end;

  [Help('Split a file into numbered parts next to it.')]
  TSplitCommand = class(TCommand)
  public
    [Positional, Required, Help('File to split.'), ValueName('FILE')]
    FileName: string;
    [Short('s'), Range(1), Help('Largest size of a part.'), ValueName('BYTES')]
    Size: Int64;
    constructor Create;
    procedure Run; override;
  end;

  [Help('Join parts into one file, in the order given.')]
  TJoinCommand = class(TCommand)
  public
    [Positional, Required, Help('Parts to join.'), ValueName('PART')]
    Parts: TArray<string>;
    [Short('o'), Required, Help('File to write.'), ValueName('FILE')]
    Output: string;
    procedure Run; override;
  end;

procedure TCommand.Report(const Line: string);
begin
  if not Quiet then
    WriteLn(Line);
end;

// What the constructor sets is the default, which the help shows.
constructor TSplitCommand.Create;
begin
  Size := 1024 * 1024;
end;

procedure TSplitCommand.Run;
begin
  var Source := TFileStream.Create(FileName, fmOpenRead);
  try
    var Count := (Source.Size - 1) div Size + 1;
    // An empty file has one empty part, also with --size 1, where the line above gives 0
    if Source.Size = 0 then
      Count := 1;
    // Digits enough for the names to sort in the order of the parts
    var Digits := Max(3, Length(IntToStr(Count)));
    for var Number := 1 to Count do
    begin
      var PartName := FileName + '.' + IntToStr(Number).PadLeft(Digits, '0');
      var Part := TFileStream.Create(PartName, fmCreate or fmExclusive);
      try
        Part.CopyFrom(Source, Min(Size, Source.Size - Source.Position));
        Report(Format('%s: %d bytes', [PartName, Part.Size]));
      finally
        Part.Close;
      end;
    end;
  finally
    Source.Close;
  end;
end;

procedure TJoinCommand.Run;
begin
  // Look at every part first, so that a missing one leaves no half-written file
  for var PartName in Parts do
    TFileStream.Create(PartName, fmOpenRead).Close;
  var Target := TFileStream.Create(Output, fmCreate or fmExclusive);
  try
    for var PartName in Parts do
    begin
      var Part := TFileStream.Create(PartName, fmOpenRead);
      try
        Target.CopyFrom(Part);
      finally
        Part.Close;
      end;
    end;
    Report(Format('%s: %d bytes from %d parts', [Output, Target.Size, Length(Parts)]));
  finally
    Target.Close;
  end;
end;

// Runs the subcommand and returns the exit code. Problem is what went wrong, or empty.
function Execute(const Command: TCommand; out Problem: string): Integer;
begin
  Problem := '';
  Result := 0;
  try
    // The object is of the class of the subcommand, so a virtual method is all it takes to get
    // to its code. `if Command is TSplitCommand then` works too.
    Command.Run;
  except
    // Every failure of a TFileStream: opening, creating, reading, writing
    on E: EStreamError do
    begin
      Problem := E.Message;
      Result := 1;
    end;
  end;
end;

// Shows a command line and what it does. TryParse returns what Parse would write and the exit
// code it would end the program with.
procedure Show(const Args: TArray<string>);
begin
  WriteLn('$ file_parts ', string.Join(' ', Args));
  var Command: TCommand;
  var Outcome: TCommandLineResult;
  var Code := 0;
  if TCommandLine.TryParse<TCommand>(Args, Command, Outcome) then
  begin
    var Problem: string;
    Code := Execute(Command, Problem);
    if Problem <> '' then
      WriteLn('error: ', Problem);
  end
  else
  begin
    Write(Outcome.Text);
    Code := Outcome.ExitCode;
  end;
  WriteLn('(exit code ', Code, ')');
  WriteLn;
end;

procedure Demo;
begin
  // Files in memory: the demo leaves nothing on the disk
  TFileSystem.Install(TMemoryFileSystem.Create);
  try
    TFile.WriteAllText('notes.txt', 'Split me into parts, please.');
    Show(['--help']);
    Show(['split', '--help']);
    Show(['split', '--size', '10', 'notes.txt']);
    Show(['join', '-o', 'copy.txt', 'notes.txt.001', 'notes.txt.002', 'notes.txt.003']);
    WriteLn('copy.txt: ', TFile.ReadAllText('copy.txt'));
    WriteLn;
    // The common option, before the subcommand
    Show(['--quiet', 'split', 'copy.txt']);
    // Mistakes in the command line, and a file that is not there
    Show(['splt', 'notes.txt']);
    Show(['join', 'notes.txt.001']);
    Show(['split', '--size', '0', 'notes.txt']);
    Show(['split', 'missing.txt']);
  finally
    TFileSystem.Uninstall;
  end;
end;

begin
  if ParamCount = 0 then
    Demo
  else
  begin
    // Parse writes the help to standard output and mistakes to standard error, and ends the
    // program with 0 or 2. When it returns, there is a subcommand to run.
    var Command := TCommandLine.Parse<TCommand>;
    var Problem: string;
    var Code := Execute(Command, Problem);
    if Problem <> '' then
      WriteLn(ErrOutput, 'error: ', Problem);
    Halt(Code);
  end;
end.
