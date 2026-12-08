program RecordPlaceCopyIntf;

// A record holding an interface, kept in an array and in an instance, assigned whole from one
// place to the other: the interface the target held is let go of during the assignment (no
// temporary keeps a copy of the record), after the new values are taken.

uses
  System.SysUtils;

type
  TNote = class(TInterfacedObject, IInterface)
    FName: string;
    constructor Create(const AName: string);
    destructor Destroy; override;
  end;
  TItem = record
    Name: string;
    Ref: IInterface;
  end;
  THolder = class
    R: TItem;
  end;

var
  L: array of TItem;
  H: THolder;
  Stage: string;

constructor TNote.Create(const AName: string);
begin
  FName := AName;
end;

destructor TNote.Destroy;
begin
  WriteLn('destroy ', FName, ' (', Stage, ')');
  inherited;
end;

// The notes are made here, so that no temporary of the main block keeps them
procedure SetUp;
begin
  SetLength(L, 2);
  L[0].Name := 'zero';
  L[0].Ref := TNote.Create('a');
  L[1].Name := 'one';
  H := THolder.Create;
  H.R.Name := 'old';
  H.R.Ref := TNote.Create('b');
end;

begin
  SetUp;
  Stage := 'first copy';
  H.R := L[0];
  Stage := 'after the first copy';
  WriteLn(H.R.Name);
  L[0].Ref := nil;
  Stage := 'second copy';
  H.R := L[1];
  Stage := 'after the second copy';
  WriteLn(H.R.Name);
  L[0] := L[1];
  Stage := 'end';
  H.Free;
  WriteLn('done');
end.
