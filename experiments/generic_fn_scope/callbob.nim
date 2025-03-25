import mybob
import theirbob

# bob() definition 1
proc bob*(on: MyBob) =
  echo("callbob.bob()")

proc call_bob*[T](on: T) =
  on.bob()
