import { useEffect, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { userManager } from '@/auth'

export default function Callback() {
  const navigate = useNavigate()
  const [error, setError] = useState<string>()
  const started = useRef(false) // StrictMode runs effects twice; the code can be redeemed once
  useEffect(() => {
    if (started.current) return
    started.current = true
    userManager.signinRedirectCallback().then(() => navigate('/', { replace: true }), (e) => setError(String(e)))
  }, [navigate])
  return <p className="p-8">{error ? `Sign-in failed: ${error}` : 'Signing in…'}</p>
}
