#!/usr/bin/env python3
"""Exercise a Ratatui binary with synthetic terminal input in a PTY.

Usage: python3 scripts/verify-ratatui-enhanced-pty.py BINARY RAW_OUTPUT [--fallback|--forced-press-only|--overlap|--stop-overlap|--ctrl-c|--fallback-ctrl-c|--small-restart|--fallback-small-restart]
RAW_OUTPUT must not exist. This is not a real-terminal or physical-input test.
"""
import sys
import os,pty,fcntl,termios,struct,subprocess,select,time,codecs,re,signal
if len(sys.argv) not in (3, 4) or (len(sys.argv) == 4 and sys.argv[3] not in ('--fallback', '--forced-press-only', '--overlap', '--stop-overlap', '--ctrl-c', '--fallback-ctrl-c', '--small-restart', '--fallback-small-restart')):
 raise SystemExit(__doc__)
binary, raw_output = sys.argv[1:3]
forced = len(sys.argv) == 4 and sys.argv[3] == '--forced-press-only'
fallback = len(sys.argv) == 4 and sys.argv[3] in ('--fallback', '--forced-press-only', '--fallback-ctrl-c', '--fallback-small-restart')
overlap = len(sys.argv) == 4 and sys.argv[3] == '--overlap'
stop_overlap = len(sys.argv) == 4 and sys.argv[3] == '--stop-overlap'
ctrl_c = len(sys.argv) == 4 and sys.argv[3] in ('--ctrl-c', '--fallback-ctrl-c')
small_restart = len(sys.argv) == 4 and sys.argv[3] in ('--small-restart', '--fallback-small-restart')
if os.path.exists(raw_output):
 raise SystemExit('Refusing to overwrite raw output: ' + raw_output)
m,s=pty.openpty(); fcntl.ioctl(s,termios.TIOCSWINSZ,struct.pack('HHHH',30,100,0,0)); before=termios.tcgetattr(s)
p=subprocess.Popen([binary, *(['--press-only-input'] if forced else [])],stdin=s,stdout=s,stderr=s,start_new_session=True,env={**os.environ,'TERM':'xterm-256color'})
log=b''; buf=''; dec=codecs.getincrementaldecoder('utf-8')('replace'); screen=[[' ']*100 for _ in range(30)]; row=col=0; query=False

def pump(duration):
 global log,buf,row,col,query
 end=time.monotonic()+duration
 while time.monotonic()<end:
  if not select.select([m],[],[],.03)[0]: continue
  try: data=os.read(m,65536)
  except OSError: break
  if not data: break
  log+=data
  if not query and b'\x1b[?u\x1b[c' in log:
   os.write(m, b'\x1b[?1;2c' if fallback else b'\x1b[?1u\x1b[?1;2c'); query=True
  buf+=dec.decode(data)
  while buf:
   if buf[0]=='\x1b':
    if len(buf)<2: break
    if buf[1]=='[':
     match=re.match(r'\x1b\[([0-9;?<>:]*)([ -/]*)([@-~])',buf)
     if not match: break
     args,_,cmd=match.groups(); buf=buf[match.end():]
     try: nums=[int(x or 0) for x in args.split(';')]
     except ValueError: continue
     if cmd in 'Hf': row=max(0,(nums[0] if nums else 1)-1); col=max(0,(nums[1] if len(nums)>1 else 1)-1)
     elif cmd=='C': col+=nums[0] or 1
     elif cmd=='D': col=max(0,col-(nums[0] or 1))
     elif cmd=='A': row=max(0,row-(nums[0] or 1))
     elif cmd=='B': row+=nums[0] or 1
     elif cmd=='J' and nums[0]==2: screen[:]=[[' ']*100 for _ in range(30)]
     elif cmd=='K' and row<30: screen[row][col:]=[' ']*(100-col)
     continue
    buf=buf[2:]; continue
   ch=buf[0]; buf=buf[1:]
   if ch=='\r': col=0
   elif ch=='\n': row=min(29,row+1)
   elif ch=='\b': col=max(0,col-1)
   elif ord(ch)>=32:
    if row<30 and col<100: screen[row][col]=ch
    col+=1

def paddle():
 # Ignore isolated ball cells when the ball crosses the paddle columns.
 rows=[(i, ''.join(line[5:7])) for i,line in enumerate(screen) if any(c in '█▄▀' for c in line[5:7])]
 groups=[]
 for item in rows:
  if not groups or item[0] != groups[-1][-1][0]+1: groups.append([])
  groups[-1].append(item)
 return tuple(max(groups, key=len)) if groups else ()
def state(expected):
 assert expected in ''.join(screen[0]), (expected, ''.join(screen[0]))
def check_mode():
 assert query != forced, ('unexpected capability query state', query, forced)
 assert (b'\x1b[>11u' in log) != fallback, 'wrong keyboard protocol negotiated'
 assert 'W/S move' in ''.join(screen[1]), 'movement help missing'
def send(seq,secs=.14): os.write(m,seq); pump(secs)
try:
 deadline = time.monotonic() + 4
 while 'Ready' not in ''.join(screen[0]) and p.poll() is None and time.monotonic() < deadline:
  pump(.1)
 state('Ready')
 if small_restart:
  check_mode()
  space = b' ' if fallback else b'\x1b[32;1:1u'
  restart = b'r' if fallback else b'\x1b[114;1:1u'
  quit_key = b'q' if fallback else b'\x1b[113;1:1u'
  state('Ready'); send(space); state('Playing')
  deadline=time.monotonic()+12
  score=None
  while time.monotonic()<deadline:
   pump(.2)
   match=re.search(r'YOU (\d+) : (\d+) CPU', ''.join(screen[0]))
   if match and int(match.group(1))+int(match.group(2))>0:
    score=match.groups(); break
  assert score is not None, 'no point scored before deadline'
  fcntl.ioctl(s,termios.TIOCSWINSZ,struct.pack('HHHH',15,40,0,0))
  os.kill(p.pid,signal.SIGWINCH); pump(.3)
  assert 'Terminal too small' in ''.join(screen[0]), ''.join(screen[0])
  send(space)
  send(restart)
  fcntl.ioctl(s,termios.TIOCSWINSZ,struct.pack('HHHH',30,100,0,0))
  os.kill(p.pid,signal.SIGWINCH); pump(.3); state('Paused')
  match=re.search(r'YOU (\d+) : (\d+) CPU', ''.join(screen[0]))
  assert match and match.groups()==score, ('restart changed score while too small', score, match.groups() if match else None)
  send(restart); state('Playing')
  match=re.search(r'YOU (\d+) : (\d+) CPU', ''.join(screen[0]))
  assert match and match.groups()==('0','0'), 'restart did not work after resize'
  fcntl.ioctl(s,termios.TIOCSWINSZ,struct.pack('HHHH',15,40,0,0))
  os.kill(p.pid,signal.SIGWINCH); pump(.3)
  assert 'Terminal too small' in ''.join(screen[0]), ''.join(screen[0])
  send(quit_key); assert p.wait(timeout=2)==0
  assert termios.tcgetattr(s)==before, 'terminal attributes not restored'
  print('PASS ' + ('fallback' if fallback else 'enhanced') + ': restart ignored while too small; score preserved; restart works after resize; Q exits while too small and restores terminal attributes')
 elif ctrl_c:
  assert query, 'terminal capability negotiation did not complete'
  state('Ready')
  send(b' ' if fallback else b'\x1b[32;1:1u'); state('Playing')
  send(b'c' if fallback else b'\x1b[99;1:1u')
  state('Playing')
  assert p.poll() is None, 'plain C must not quit'
  send(b'\x03' if fallback else b'\x1b[99;5:1u')
  assert p.wait(timeout=2)==0, 'Ctrl+C did not exit cleanly'
  assert termios.tcgetattr(s)==before, 'terminal attributes not restored'
  assert b'\x1b[?1049l' in log and b'\x1b[?25h' in log, 'screen or cursor restoration sequence missing'
  print('PASS ' + ('fallback' if fallback else 'enhanced') + ' Ctrl+C exits, restores terminal attributes and emits screen/cursor restoration')
 elif fallback:
  check_mode()
  state('Ready'); initial=paddle()
  send(b' '); state('Playing')
  send(b'w',.24); stopped=paddle()
  assert stopped and stopped[0][0] < initial[0][0], (initial,stopped)
  pump(.2)
  assert paddle() == stopped, (stopped,paddle())
  send(b's',.24); down=paddle()
  assert down[0][0] > stopped[0][0], (stopped,down)
  send(b' '); state('Paused'); paused=paddle()
  send(b' '); state('Playing'); pump(.2)
  assert paddle() == paused, (paused,paddle())
  send(b'\x1b[O'); state('Paused')
  send(b' '); state('Paused'); send(b'r'); state('Paused')
  send(b'q'); state('Paused'); assert p.poll() is None, 'unfocused Q exited'
  send(b'\x1b[I'); state('Paused'); send(b' '); state('Playing')
  send(b'q'); assert p.wait(timeout=2)==0
  assert termios.tcgetattr(s)==before, 'terminal attributes not restored'
  print('PASS press-only: bounded W/S movement without release; focus loss ignored actions; Q exited; termios restored')
  print('player paddle top rows:',initial[0][0],stopped[0][0],down[0][0],paused[0][0])
 elif stop_overlap:
  check_mode()
  state('Ready'); send(b'\x1b[32;1:1u'); state('Playing')
  send(b'\x1b[120;1:1u', .03) # X press
  send(b'\x1b[115;1:1u', .10) # S pressed after X
  before_repeat = paddle()
  send(b'\x1b[120;1:2u', .12) # X repeat must not stop S
  after_repeat = paddle()
  assert after_repeat[0][0] > before_repeat[0][0], (before_repeat, after_repeat)
  send(b'\x1b[120;1:3u', .12) # X release must not stop S
  after_release = paddle()
  assert after_release[0][0] > after_repeat[0][0], (after_repeat, after_release)
  send(b'\x1b[115;1:3u', .12); stopped = paddle(); pump(.15)
  assert paddle() == stopped, (stopped, paddle())
  send(b'\x1b[113;1:1u'); assert p.wait(timeout=2)==0
  assert termios.tcgetattr(s)==before, 'terminal attributes not restored'
  print('PASS enhanced: X repeat and release preserve newer S movement; S release stops; Q exits; termios restored')
  print('player paddle top rows:', before_repeat[0][0], after_repeat[0][0], after_release[0][0])
 elif overlap:
  check_mode()
  state('Ready'); send(b'\x1b[32;1:1u'); state('Playing'); initial=paddle()
  send(b'\x1b[119;1:1u',.12); up=paddle()
  assert up[0][0] < initial[0][0], (initial,up)
  send(b'\x1b[115;1:1u'); opposed=paddle(); pump(.2)
  assert paddle() == opposed, (opposed,paddle())
  send(b'\x1b[119;1:3u',.2); down=paddle()
  assert down[0][0] > opposed[0][0], (opposed,down)
  send(b'\x1b[115;1:3u'); stopped=paddle(); pump(.2)
  assert paddle() == stopped, (stopped,paddle())
  send(b'\x1b[119;1:1u',.08); send(b'\x1b[1;1:1A',.08)
  send(b'\x1b[119;1:3u',.12); alias=paddle(); pump(.12)
  assert paddle()[0][0] < alias[0][0], (alias,paddle())
  send(b'\x1b[1;1:3A'); released=paddle(); pump(.2)
  assert paddle() == released, (released,paddle())
  send(b'\x1b[113;1:1u'); assert p.wait(timeout=2)==0
  assert termios.tcgetattr(s)==before, 'terminal attributes not restored'
  print('PASS opposing W/S cancel; releasing W leaves S moving; releasing S stops; Up remains held after W release; releasing Up stops; Q exits; termios restored')
  print('player paddle top rows:',initial[0][0],up[0][0],opposed[0][0],down[0][0],stopped[0][0],alias[0][0],released[0][0])
 else:
  check_mode()
  state('Ready'); initial=paddle()
  send(b'\x1b[119;1:1u') # W first pressed while Ready.
  send(b'\x1b[32;1:1u'); state('Playing')
  send(b'\x1b[119;1:2u',.2); assert paddle() == initial, 'Ready press or repeat rearmed movement'
  send(b'\x1b[119;1:3u')
  send(b'\x1b[119;1:1u',.17); moving=paddle()
  assert moving and moving != initial and moving[0][0] < initial[0][0], (initial,moving)
  send(b'\x1b[32;1:1u'); state('Paused'); paused=paddle()
  send(b'\x1b[115;1:1u') # S first pressed while Paused.
  send(b'\x1b[32;1:1u'); state('Playing')
  send(b'\x1b[119;1:2u',.12); send(b'\x1b[115;1:2u',.12); repeated=paddle()
  assert repeated == paused, (paused,repeated)
  send(b'\x1b[115;1:3u')
  send(b'\x1b[119;1:3u')
  send(b'\x1b[119;1:1u',.17); fresh=paddle()
  assert fresh != repeated and fresh[0][0] < repeated[0][0], (repeated,fresh)
  send(b'\x1b[119;1:3u'); released=paddle(); pump(.2)
  assert paddle() == released, (released,paddle())
  # Inject the terminal focus-loss sequence while down is held.
  send(b'\x1b[115;1:1u',.17); before_focus=paddle()
  send(b'\x1b[O'); state('Paused'); focus_paused=paddle()
  # Queued action bytes after focus loss must not resume, restart or quit.
  send(b'\x1b[32;1:1u'); state('Paused')
  send(b'\x1b[114;1:1u'); state('Paused')
  send(b'\x1b[113;1:1u'); state('Paused'); assert p.poll() is None, 'unfocused Q exited'
  send(b'\x1b[I'); state('Paused')
  send(b'\x1b[32;1:1u'); state('Playing'); pump(.2)
  assert paddle() == focus_paused, (focus_paused,paddle())
  # Re-arm movement before resize, then confirm it remains cleared on resume.
  send(b'\x1b[115;1:3u'); send(b'\x1b[115;1:1u',.17)
  assert paddle() != focus_paused, (focus_paused,paddle())
  # Deliver an actual PTY dimension change plus SIGWINCH to the child.
  fcntl.ioctl(s,termios.TIOCSWINSZ,struct.pack('HHHH',15,40,0,0))
  os.kill(p.pid,signal.SIGWINCH); pump(.3)
  assert 'Terminal too small' in ''.join(screen[0]), ''.join(screen[0])
  fcntl.ioctl(s,termios.TIOCSWINSZ,struct.pack('HHHH',30,100,0,0))
  os.kill(p.pid,signal.SIGWINCH); pump(.3); state('Paused')
  send(b'\x1b[32;1:1u'); state('Playing'); resized=paddle(); pump(.2)
  assert paddle() == resized, (resized,paddle())
  print('PASS synthetic focus loss ignored Space/R/Q until focus gain; PTY resize paused play and cleared movement')
  send(b'\x1b[113;1:1u'); assert p.wait(timeout=2)==0
  assert termios.tcgetattr(s)==before, 'terminal attributes not restored'
  print('PASS enhanced protocol; Ready/Paused presses and repeats ignored; ready -> playing -> paused -> playing; W press moved; held repeat after pause stayed stopped; fresh press moved; release stopped; Q exited; termios restored')
  print('player paddle top rows:',initial[0][0],moving[0][0],paused[0][0],repeated[0][0],fresh[0][0])
finally:
 if p.poll() is None: p.terminate(); p.wait(timeout=2)
 os.close(m); os.close(s)
 with open(raw_output, 'xb') as output: output.write(log)
