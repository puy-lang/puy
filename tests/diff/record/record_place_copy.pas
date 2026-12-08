program RecordPlaceCopy;

// A record or static array kept flat in an array, a record or an instance, assigned whole from
// another such place of the same type (copied place to place without a temporary): the copy
// takes the source's values, counts its strings and dynamic arrays, stays independent of the
// source afterwards, and works for the same place, a place read from a default record, nested
// static arrays and places with variable indices.

uses
  System.SysUtils;

type
  TItem = record
    Name: string;
    Tags: TArray<Integer>;
    N: Integer;
  end;
  TPair = array[0..1] of TItem;
  TBox = record
    Items: TPair;
    Note: string;
  end;
  THolder = class
    R: TItem;
    P: TPair;
    B: TBox;
  end;

var
  L: TArray<TItem>;
  Boxes: TArray<TBox>;
  G: TBox;
  H: THolder;
  I, J: Integer;

procedure Show(const What: string; const R: TItem);
begin
  WriteLn(What, ': ', R.Name, ' ', Length(R.Tags), ' ', R.N);
end;

function Pick(K: Integer): Integer;
begin
  WriteLn('pick ', K);
  Result := K;
end;

begin
  SetLength(L, 4);
  for I := 0 to 3 do
  begin
    L[I].Name := 'n' + IntToStr(I);
    SetLength(L[I].Tags, I);
    L[I].N := I * 10;
  end;
  H := THolder.Create;
  try
    // An element to an instance's field, then the element changed: the field keeps its copy
    H.R := L[2];
    L[2].Name := L[2].Name + '!';
    SetLength(L[2].Tags, 5);
    Show('field', H.R);
    Show('elem', L[2]);
    // An element to another, with variable indices
    I := 3;
    J := 1;
    L[J] := L[I];
    Show('copied', L[1]);
    L[3].Tags[0] := 7;
    WriteLn(Length(L[1].Tags), ' ', L[1].Tags[0], ' ', L[3].Tags[0]);
    // The same place
    L[I] := L[I];
    Show('same', L[3]);
    // An instance's field back to an element
    L[0] := H.R;
    Show('back', L[0]);
    // Elements of a static array in an instance's field
    H.P[0] := L[1];
    H.P[1] := H.P[0];
    H.P[0].N := 99;
    Show('p0', H.P[0]);
    Show('p1', H.P[1]);
    // A static array whole, between an instance and a dynamic array of records
    SetLength(Boxes, 2);
    Boxes[0].Items := H.P;
    Boxes[0].Note := 'box';
    H.B := Boxes[0];
    Boxes[0].Items[1].Name := 'changed';
    Show('box', H.B.Items[1]);
    WriteLn(H.B.Note, ' ', Boxes[0].Items[1].Name);
    // From a global record never written (its default value)
    Boxes[1].Items[0] := G.Items[1];
    Show('default', Boxes[1].Items[0]);
    H.B := G;
    WriteLn('[', H.B.Note, '] ', Length(H.B.Items[0].Tags));
    // The indices of the target, then those of the source
    L[Pick(2)] := L[Pick(0)];
    Show('picked', L[2]);
    // An index out of range on either side
    try
      L[5] := L[0];
    except
      on E: ERangeError do
        WriteLn('target: ', E.ClassName);
    end;
    try
      L[0] := L[5];
    except
      on E: ERangeError do
        WriteLn('source: ', E.ClassName);
    end;
    Show('kept', L[0]);
  finally
    H.Free;
  end;
end.
