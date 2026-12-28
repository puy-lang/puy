// puy-test: test-fs=slow, clock=0
program FileWriteMoved;

// TFileStream.WriteMoved(Buffer) writes the array of a variable and leaves the variable nil, so
// that nothing changes the array through it while the write waits
// (docs/spec/stdlib/System.Classes/TStream.md 3.2). It returns whether nothing else referred to
// the array. When the write fails the variable has its array back, unless the write was left
// behind (AbandonBlocking).

uses
  System.SysUtils, System.Classes, System.IOUtils, Puy.Paths, Puy.Tasks;

const
  Size = 8192;

type
  TFrame = record
    Data: TBytes;
  end;
  // A file system of the program, whose files take what they are given or fail
  TNullFile = class(TRefObject, IFileHandle)
  private
    FFail: Boolean;
  public
    constructor Create(AFail: Boolean);
    function Read(Count: Integer): TArray<Byte>;
    procedure Write(const Bytes: TArray<Byte>; Offset, Count: Integer);
    function Seek(const Offset: Int64; Origin: TFileSeekOrigin): Int64;
    function GetSize: Int64;
    procedure SetSize(const Size: Int64);
    procedure Flush;
    procedure Close;
  end;
  TFileOver = class(TFileStream)
  public
    class function Over(const F: IFileHandle): TFileStream; static;
  end;

var
  Gates: Integer = 0;
  Global: TBytes;

constructor TNullFile.Create(AFail: Boolean);
begin
  inherited Create;
  FFail := AFail;
end;

function TNullFile.Read(Count: Integer): TArray<Byte>;
begin
  Result := nil;
end;

procedure TNullFile.Write(const Bytes: TArray<Byte>; Offset, Count: Integer);
begin
  if FFail then
    raise EInOutError.Create('full');
  WriteLn('  given ', Offset, ' ', Count, ' of ', Length(Bytes));
end;

function TNullFile.Seek(const Offset: Int64; Origin: TFileSeekOrigin): Int64;
begin
  Result := 0;
end;

function TNullFile.GetSize: Int64;
begin
  Result := 0;
end;

procedure TNullFile.SetSize(const Size: Int64);
begin
end;

procedure TNullFile.Flush;
begin
end;

procedure TNullFile.Close;
begin
end;

class function TFileOver.Over(const F: IFileHandle): TFileStream;
begin
  Result := CreateOver(F, 'own.bin');
end;

function Pattern(N: Integer = Size): TBytes;
begin
  SetLength(Result, N);
  for var I := 0 to N - 1 do
    Result[I] := Byte(I * 7 mod 256);
end;

function Describe(const Data: TBytes): string;
begin
  var Sum := 0;
  for var B in Data do
    Inc(Sum, B);
  Result := Format('%d bytes, sum %d', [Length(Data), Sum]);
end;

// Ends the writes waiting
procedure OpenGate;
begin
  Inc(Gates);
  TDirectory.CreateDirectory('/gate' + IntToStr(Gates));
end;

procedure Show(E: Exception);
begin
  WriteLn('  ', E.ClassName, ': ', E.Message);
end;

procedure Alone;
begin
  // No other task: written at once
  var S := TFileStream.Create('alone.bin', fmCreate);
  var A := Pattern;
  WriteLn('alone ', S.WriteMoved(A), ', left ', Length(A));
  // At the position, and the variable is used again
  A := Pattern(10);
  var B := A;
  WriteLn('shared ', S.WriteMoved(A), ', left ', Length(A), ' and ', Describe(B));
  WriteLn('now one ', S.WriteMoved(B), ', left ', Length(B));
  WriteLn('empty ', S.WriteMoved(B), ', position ', S.Position);
  S.Close;
  WriteLn('  the file: ', Describe(TFile.ReadAllBytes('alone.bin')));
end;

procedure WhileWaiting;
begin
  // Another task sees the variable empty and gives it another value
  var S := TFileStream.Create('a.bin', fmCreate);
  var A := Pattern;
  var T := TTask.Future(procedure begin WriteLn('waited ', S.WriteMoved(A)); end);
  Sleep(1);
  WriteLn('meanwhile ', Length(A));
  A := [1, 2, 3];
  A[0] := 9;
  OpenGate;
  T.Wait;
  WriteLn('  after: ', Describe(A), '; the file: ', Describe(TFile.ReadAllBytes('a.bin')));

  // Changed through the other variable: the file has what the array held
  A := Pattern;
  var B := A;
  S.Position := 0;
  T := TTask.Future(procedure begin WriteLn('waited, shared ', S.WriteMoved(A)); end);
  Sleep(1);
  B[0] := 100;
  OpenGate;
  T.Wait;
  WriteLn('  left ', Length(A), ' and ', Describe(B), '; the file: ',
      Describe(TFile.ReadAllBytes('a.bin')));

  // A global variable, a field and an element
  var Frame := Default(TFrame);
  Frame.Data := Pattern;
  var List: TArray<TBytes> := [Pattern(4096), Pattern(5000)];
  Global := Pattern;
  T := TTask.Future(
    procedure
    begin
      WriteLn('places ', S.WriteMoved(Global), ' ', S.WriteMoved(Frame.Data), ' ',
          S.WriteMoved(List[1]));
    end);
  for var I := 1 to 3 do
  begin
    Sleep(1);
    OpenGate;
  end;
  T.Wait;
  WriteLn('  left ', Length(Global), ' ', Length(Frame.Data), ' ', Length(List[0]), ' ',
      Length(List[1]), '; size ', S.Size);
  S.Close;
end;

// Writes A in a scope that leaves the write behind
procedure Abandon(S: TFileStream; var A: TBytes);
begin
  var Data := A;
  A := nil;
  try
    TTask.WithTimeout(10, procedure begin S.WriteMoved(Data); end,
      [TTimeoutOption.AbandonBlocking]);
  except
    on E: ETimeoutError do Show(E);
  end;
  WriteLn('  left ', Length(Data));
end;

procedure Failures;
begin
  var A := Pattern;
  var B := A;
  // The write fails: the same array as before is back
  var S := TFileStream.Create('a.bin', fmOpenRead);
  try
    S.WriteMoved(A);
  except
    on E: EWriteError do Show(E);
  end;
  A[0] := 5;
  WriteLn('  kept ', Length(A), ', still shared ', B[0]);
  S.Close;
  try
    S.WriteMoved(A);
  except
    on E: EStreamError do Show(E);
  end;
  WriteLn('  kept ', Length(A));

  // The deadline waits for the write: it is in the file, and the variable has the array. What was
  // put in the variable meanwhile is gone
  S := TFileStream.Create('b.bin', fmCreate);
  TTask.Future(
    procedure
    begin
      Sleep(5);
      A := [1];
      Sleep(20);
      OpenGate;
    end);
  try
    TTask.WithTimeout(10, procedure begin S.WriteMoved(A); end);
  except
    on E: ETimeoutError do Show(E);
  end;
  WriteLn('  kept ', Describe(A), '; the file: ', Describe(TFile.ReadAllBytes('b.bin')));

  // Left behind: the write still reads the array, so the variable stays empty
  Abandon(S, A);
  // The stream is broken: the next write reads nothing, and its variable keeps the array
  A := Pattern;
  try
    S.WriteMoved(A);
  except
    on E: EStreamError do Show(E);
  end;
  WriteLn('  kept ', Length(A));
  OpenGate;
end;

procedure Hold(var B: Byte);
begin
  Sleep(10);
  B := 9;
end;

// Another task uses the stream while the write waits
procedure Together;
begin
  // The other task leaves its own write behind; this one ends with its deadline, not left behind
  var S := TFileStream.Create('d.bin', fmCreate);
  var A := Pattern;
  var T := TTask.Future(
    procedure
    begin
      try
        TTask.WithTimeout(20, procedure begin S.WriteMoved(A); end);
      except
        on E: ETimeoutError do Show(E);
      end;
    end);
  Sleep(1);
  var B := Pattern;
  Abandon(S, B);
  Sleep(20);
  OpenGate;
  T.Wait;
  WriteLn('  the other kept ', Length(A));

  // This task leaves its write behind; the other one's does not end its own way
  S := TFileStream.Create('e.bin', fmCreate);
  T := TTask.Future(procedure begin Sleep(5); S.WriteBuffer([1, 2, 3], 3); end);
  A := Pattern;
  Abandon(S, A);
  OpenGate;
  T.Wait;

  // Closed while the write waits
  S := TFileStream.Create('f.bin', fmCreate);
  A := Pattern;
  T := TTask.Future(procedure begin WriteLn('closed ', S.WriteMoved(A), ', left ', Length(A)); end);
  Sleep(1);
  S.Close;
  OpenGate;
  T.Wait;

  // An element lent to a var parameter of another task: refused, and the variable has the array back
  S := TFileStream.Create('g.bin', fmCreate);
  Global := Pattern;
  T := TTask.Future(procedure begin Hold(Global[1]); end);
  Sleep(1);
  try
    S.WriteMoved(Global);
  except
    on E: EAliasError do Show(E);
  end;
  WriteLn('  kept ', Length(Global), ', written ', S.Size);
  // The element is given back to the array the variable has then
  Global := [1, 2];
  T.Wait;
  WriteLn('  given back ', Global[1]);
end;

procedure OtherFiles;
begin
  // A stream without a handle of the host's: one of a directory, and one on a file of the program
  var Scope := TDirectoryScope.Create('/work');
  var S := Scope.Open('c.bin', TFileMode.fmCreateNew);
  var A := Pattern;
  Abandon(S, A);
  OpenGate;
  A := Pattern;
  WriteLn('own file ', TFileOver.Over(TNullFile.Create(False)).WriteMoved(A), ', left ', Length(A));
  A := Pattern;
  try
    TFileOver.Over(TNullFile.Create(True)).WriteMoved(A);
  except
    on E: EWriteError do Show(E);
  end;
  WriteLn('  kept ', Length(A));
  // It is given the array as it is, a lent element too
  Global := Pattern;
  var T := TTask.Future(procedure begin Hold(Global[1]); end);
  Sleep(1);
  WriteLn('own file, lent ', TFileOver.Over(TNullFile.Create(False)).WriteMoved(Global), ', left ',
      Length(Global));
  Global := [1, 2];
  T.Wait;
end;

begin
  Alone;
  WhileWaiting;
  Failures;
  Together;
  OtherFiles;
end.
