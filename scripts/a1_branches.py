"""Conservative, offline control-flow checks for the pinned A1 layer services.

Treat every judge_flag as an independent Boolean. This is a hypothesis for
testing the emitted file, not a decoder for a particular firmware revision.
"""
from itertools import product
import math

from a1_compare import require

FLAGS = ('timelapse_record_flag', 'g39_3rd_layer_detect_flag',
         'g39_detection_flag', 'g39_mass_exceed_flag')


def branches(ops, flags):
    """Expand only the bounded M622.1 / judge_flag / M622 J1 / M623 grammar."""
    stack, seen, taken = [True], [], []
    i = 0
    while i < len(ops):
        op = ops[i]
        i += 1
        if op.startswith('M622.1 '):
            require(i+1 < len(ops) and len(seen) < len(FLAGS), 'Ramo incompleto o aggiuntivo')
            key = FLAGS[len(seen)]
            default = int(key != FLAGS[-1])
            require(op == f'M622.1 S{default}' and ops[i] == 'M1002 judge_flag ' + key
                    and ops[i+1] == 'M622 J1', 'Condizione A1 inattesa')
            require(len(stack) == max(1, len(seen)), 'Annidamento errato')
            stack.append(stack[-1] and flags[key])
            seen.append(key)
            i += 2
        elif op == 'M623':
            require(len(stack) > 1, 'M623 senza apertura')
            stack.pop()
        else:
            require(len(stack) > 1 and not op.startswith(('M622', 'M623', 'M1002')),
                    'Istruzione fuori ramo')
            if stack[-1]:
                taken.append(op)
    require(len(stack) == 1 and tuple(seen) in (FLAGS, FLAGS[:-1]), 'Struttura A1 incompleta')
    return taken, len(seen) == len(FLAGS)


def audit(ops, resume, entry, layer, top):
    """Check all return paths. Invalidate position after an opaque operation.
    No inference about the internal motion, offsets or physical reach of G39.
    """
    rows = []
    x, y, z = entry
    require(all(math.isfinite(v) and 0 <= v <= 256 for v in entry)
            and z >= top + 0.4 - 2e-6, 'Quota iniziale di servizio insufficiente')
    for bits in product((False, True), repeat=len(FLAGS)):
        taken, has_mass = branches(ops, dict(zip(FLAGS, bits)))
        video, third, detection, mass = bits
        expected = (int(video), int(layer == 3 and third),
                    int(has_mass and layer > 3 and third and detection and mass))
        actions = ('M971 S11 C11 O0', 'G39 S1', 'G39.3 S1')
        require(tuple(taken.count(cmd) for cmd in actions) == expected, 'Azioni condizionali errate')
        require(resume[:3] == ['G90', 'M83', 'M204 S1500'] and len(resume) == 5,
                'Ripristino delle modalità mancante')
        pos = list(entry)
        outside = []
        for cmd in taken + resume[3:]:
            name, *params = cmd.split()
            if cmd in actions:
                # The last commanded coordinates do not prove a physical position.
                pos = [None] * 3
            elif name in ('G0', 'G1'):
                args = {p[0]: float(p[1:]) for p in params}
                require(len(params) == len(args) and set(args) <= set('XYZF')
                        and all(math.isfinite(v) for v in args.values()), 'Movimento servizio errato')
                if 'Z' in args:
                    require(not ('X' in args or 'Y' in args) and z-2e-6 <= args['Z'] <= 256,
                            'Quota di servizio insufficiente o discesa combinata')
                    pos[2] = args['Z']
                for i, axis in enumerate('XY'):
                    if axis in args:
                        pos[i] = args[axis]
                        if not 0 <= pos[i] <= 256:
                            outside.append(f'{axis}{pos[i]:g}')
            else:
                require(cmd in ('G90', 'M83', 'G92 E0', 'M400', 'M400 P200', 'M400 P300',
                                'M1004 S5 P1', 'M204 S5000', 'G392 S0'), 'Comando non modellato')
        require(resume[3].split() == ['G1', f'Z{z:.6f}', 'F600']
                and resume[4].split() == ['G1', f'X{x:.6f}', f'Y{y:.6f}', 'F6000']
                and tuple(pos) == entry, 'Rientro non deterministico')
        rows.append(dict(flags=''.join(str(int(v)) for v in bits), camera=expected[0],
                         g39=expected[1], g39_3=expected[2], outside=' '.join(outside),
                         return_x=x, return_y=y, return_z=z))
    return rows
