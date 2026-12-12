program FmtOff;
const
  // puy-fmt: off
  Table: array[0..3] of Integer = (
     1,  10,
   100, 1000);
  // puy-fmt: on
  Next  =  1;
begin
  First  ;
    // puy-fmt: off
  Kept  (  1  ,  2  );
  if A then begin   Also  ;   end;
  // puy-fmt: on
  Formatted  (  1  );
  repeat
    // puy-fmt: off
    Again   (  1  );
      ToTheEnd  ;
  until Done;
end.
