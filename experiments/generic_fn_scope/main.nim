import mybob
import theirbob
import callbob

# bob() definition 3
proc bob(on: MyBob) =
  echo("main.bob()")

mybob.MyBob().call_bob()

# There are 3 definitions of bob(MyBob)
# 1: In the same file as the generic fn call_bob() that calls bob()
# 2: In a seperate file that is imported by main
# 3: In main itself
#
# definition 1 is always used unambiguously. This means that the
# scope of the file that defines the generic function has priority.
#
# Although, uncommenting the import of theirbob into callbob
# causes main's bob to be called, I have no idea what is going on here
