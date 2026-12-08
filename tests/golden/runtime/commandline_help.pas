program CommandLineHelp;

// Puy.CommandLine (docs/spec/stdlib/Puy.CommandLine/README.md 6): the text of the help: the
// usage with the required options and the positional arguments, the [default: …] of the values
// a member starts with, the value names, and the text wrapped to 80 columns.
uses System.SysUtils, Puy.Serialization, Puy.CommandLine;

type
  TMode = (Fast, Safe);

  [Help('Copy files from one place to another. This description is long enough to be wrapped ' +
    'to the width of eighty columns.' + #10 + 'A line break starts a new line.')]
  TArgs = class
  public
    [Positional, Required, Help('Where to copy from.')]
    Source: string;
    [Positional, Help('Where to copy to.'), ValueName('DIR')]
    Targets: TArray<string>;
    [Required, Help('Who runs the copy.')]
    User: string;
    [Short('m'), Help('How to copy.')]
    Mode: TMode;
    [Help('The share of the files to copy; the text of this option is long and wraps under ' +
      'the column of the descriptions.')]
    Ratio: Double;
    [Help('Patterns to skip.')]
    Skip: TArray<string>;
    Follow: Boolean;
    Retries: Nullable<Integer>;
    Start: TDateTime;
    constructor Create;
  end;

  TPlain = record
    Level: Integer;
  end;

constructor TArgs.Create;
begin
  Mode := TMode.Safe;
  Ratio := 0.5;
  Skip := ['*.tmp', '*.bak'];
  Follow := True;
  Retries := 3;
  Start := EncodeDate(2026, 12, 2);
end;

var
  Initial: TPlain;
begin
  Write(TCommandLine.Help<TArgs>);
  WriteLn('--');
  Write(TCommandLine.Help<TPlain>);
  WriteLn('--');
  // The defaults of a record are those of the value given
  Initial.Level := 4;
  var P: TPlain;
  var Res: TCommandLineResult;
  if TCommandLine.TryParse<TPlain>(['--help'], Initial, P, Res) then
    WriteLn(P.Level)
  else
    Write(Res.Text);
end.
