import time,sys,subprocess,pathlib,resource
root=pathlib.Path(sys.argv[1])
for model in sys.argv[2:]:
 for i in range(3):
  with open(root/(pathlib.Path(model).stem+'.gcode'),'wb') as f:
   t=time.perf_counter(); subprocess.run([root/'inspect',model],stdout=f,check=True)
   print(model,time.perf_counter()-t,f.tell(),resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)
