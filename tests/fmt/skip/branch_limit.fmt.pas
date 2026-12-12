program BranchLimit;
// One block of 36 branches: the first reading and 32 more make 33 of them active, three stay
begin
  {$IF Defined(B0)}
  X := 0;
  {$ELSEIF Defined(B1)}
  X := 1;
  {$ELSEIF Defined(B2)}
  X := 2;
  {$ELSEIF Defined(B3)}
  X := 3;
  {$ELSEIF Defined(B4)}
  X := 4;
  {$ELSEIF Defined(B5)}
  X := 5;
  {$ELSEIF Defined(B6)}
  X := 6;
  {$ELSEIF Defined(B7)}
  X := 7;
  {$ELSEIF Defined(B8)}
  X := 8;
  {$ELSEIF Defined(B9)}
  X := 9;
  {$ELSEIF Defined(B10)}
  X := 10;
  {$ELSEIF Defined(B11)}
  X := 11;
  {$ELSEIF Defined(B12)}
  X := 12;
  {$ELSEIF Defined(B13)}
  X := 13;
  {$ELSEIF Defined(B14)}
  X := 14;
  {$ELSEIF Defined(B15)}
  X := 15;
  {$ELSEIF Defined(B16)}
  X := 16;
  {$ELSEIF Defined(B17)}
  X := 17;
  {$ELSEIF Defined(B18)}
  X := 18;
  {$ELSEIF Defined(B19)}
  X := 19;
  {$ELSEIF Defined(B20)}
  X := 20;
  {$ELSEIF Defined(B21)}
  X := 21;
  {$ELSEIF Defined(B22)}
  X := 22;
  {$ELSEIF Defined(B23)}
  X := 23;
  {$ELSEIF Defined(B24)}
  X := 24;
  {$ELSEIF Defined(B25)}
  X := 25;
  {$ELSEIF Defined(B26)}
  X := 26;
  {$ELSEIF Defined(B27)}
  X := 27;
  {$ELSEIF Defined(B28)}
  X := 28;
  {$ELSEIF Defined(B29)}
  X := 29;
  {$ELSEIF Defined(B30)}
  X := 30;
  {$ELSEIF Defined(B31)}
  X := 31;
  {$ELSEIF Defined(B32)}
  X:=32;
  {$ELSEIF Defined(B33)}
  X:=33;
  {$ELSEIF Defined(B34)}
  X:=34;
  {$ELSE}
  X := 99;
  {$ENDIF}
end.
