unit DropsAtEnd;

// No task can start in the finishing stage: the destructor of what an extension lets go of in a
// poll runs there once the call is done (docs/spec/extensions.md 5.4), and is not lost. Its
// exception is dropped there too, whichever poll let go of the instance.

interface

implementation

uses
  System.SysUtils, TestExt;

type
  TProbe = class(TRefObject)
    destructor Destroy; override;
  end;

destructor TProbe.Destroy;
begin
  WriteLn('  destroyed');
  raise Exception.Create('from a destructor');
end;

procedure Keep;
begin
  var P := TProbe.Create;
  KeepFunc(
    function(X: Integer): Integer
    begin
      Result := X + Ord(P <> nil);
    end);
end;

initialization

finalization
  for var At := 1 to 2 do
  begin
    Keep;
    WriteLn('ran meanwhile: ', DropFuncInPoll(At));
  end;
  WriteLn('end');
end.
