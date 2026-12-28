# Usage

1. The output differs:

   ```pascal
   WriteLn(1);
   WriteLn(2);   // => 3
   ```

2. An error in the example:

	```pascal
	WriteLn(Missing);
	```

3. The exception is somewhere else:

   ```pascal
   procedure Fail;
   begin
     raise Exception.Create('failed');
   end;

   Fail;   // raises: Exception
   ```

4. An unknown mark:

   ```pascal norun
   WriteLn(1);
   ```
